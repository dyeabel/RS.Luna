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
    pace::Spoken,
    settings::{Settings, Store},
    speech::Stage,
    supertonic::wav,
    tuning::{Mine, Tuning},
};

const FRAME: f32 = 0.03;
/// Ticho, kterým promluva končí.
const PAUSE: f32 = 0.7;
/// Po jakém tichu se promluva poprvé přepíše, kdy smí skončit povel, za kterým už nic
/// nepřijde, a kdy jiný jasný povel.
const GLANCE: f32 = 0.3;
const WHOLE: f32 = 0.4;
const SOON: f32 = 0.5;
/// Delší řeč, která Jarvisovi nepatří, se přepíše jen jednou.
const LONG_TALK: f32 = 5.0;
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
/// Nejdéle, co Jarvis s odpovědí čeká, až uživatel domluví nebo až se věta přepíše.
const YIELD: Duration = Duration::from_secs(10);
const TRANSCRIPT: Duration = Duration::from_secs(20);
/// Po zvuku, ze kterého nic nebylo, Jarvis chvíli neustupuje. Jinak by ho umlčela hudba.
const STUBBORN: Duration = Duration::from_secs(4);

/// Co ví asistent a potřebuje vědět i poslech.
#[derive(Clone, Default)]
pub struct Ear(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// Jarvis se na něco zeptal, odpověď nemusí začínat oslovením.
    expecting: AtomicBool,
    /// Jarvis čeká na svolení. Do té otázky mu bez oslovení skočit nejde.
    asking: AtomicBool,
    /// Jarvis právě mluví a mikrofon ho může slyšet.
    speaking: AtomicBool,
    /// Jarvis přemýšlí nebo mluví, ticho uživatele se zatím nepočítá.
    busy: AtomicBool,
    /// Kolik sekund ticha rozhovor vydrží. 0 = oslovovat vždy.
    patience: AtomicU64,
    /// Kolik milisekund navíc počkat, jestli uživatel myšlenku nedokončí.
    wait: AtomicU64,
    stage: Stage,
    /// Rozhovor trvá i bez oslovení. Nastavuje poslech.
    open: AtomicBool,
    /// Kdy uživatel držel klávesu. Tu větu vyřizuje Hex sám.
    key: Mutex<Option<(Instant, Option<Instant>)>>,
    /// Co se Jarvis naučil o hlasu uživatele a právě běžící doladění.
    mine: Mutex<Mine>,
    tuning: Mutex<Option<Tuning>>,
    /// Kdy uživatel domluvil poslední předanou větu.
    spoken: Mutex<Option<Spoken>>,
}

/// Co se u asistenta právě děje.
#[derive(Clone, Copy, Default)]
pub struct Situation {
    pub expecting: bool,
    pub asking: bool,
    pub speaking: bool,
    pub busy: bool,
    pub patience: u16,
    pub wait: Duration,
}

impl Ear {
    pub fn new(stage: Stage) -> Self {
        Self(Arc::new(Shared {
            stage,
            ..Shared::default()
        }))
    }

    pub fn update(&self, now: Situation) {
        self.0.expecting.store(now.expecting, Ordering::Relaxed);
        self.0.asking.store(now.asking, Ordering::Relaxed);
        self.0.speaking.store(now.speaking, Ordering::Relaxed);
        self.0.busy.store(now.busy, Ordering::Relaxed);
        self.0
            .patience
            .store(now.patience.into(), Ordering::Relaxed);
        let wait = now.wait.as_millis() as u64;
        self.0.wait.store(wait, Ordering::Relaxed);
    }

    /// Mluví právě uživatel? Jarvis zatím nic neříká ani nedělá.
    pub fn is_user_talking(&self) -> bool {
        self.0.stage.is_held()
    }

    #[cfg(test)]
    pub fn is_expecting(&self) -> bool {
        self.0.expecting.load(Ordering::Relaxed)
    }

    /// Kdy uživatel domluvil větu, kterou poslech právě předal.
    pub fn take_spoken(&self) -> Option<Spoken> {
        self.0.spoken.lock().unwrap().take()
    }

    /// Slyší Jarvis právě i na věty bez oslovení?
    pub fn is_open(&self) -> bool {
        self.0.open.load(Ordering::Relaxed)
    }

    /// Začne doladění na hlas uživatele. Dokud běží, Jarvis na nic jiného neslyší.
    pub fn tune(&self) {
        let mine = self.0.mine.lock().unwrap().clone();
        *self.0.tuning.lock().unwrap() = Some(Tuning::new(mine, Instant::now()));
    }

    pub fn tuning(&self) -> Option<Tuning> {
        self.0.tuning.lock().unwrap().clone()
    }

    pub fn change_tuning(&self, change: impl FnOnce(&mut Tuning)) {
        if let Some(tuning) = &mut *self.0.tuning.lock().unwrap() {
            change(tuning);
        }
    }

    pub fn close_tuning(&self) {
        *self.0.tuning.lock().unwrap() = None;
    }

    fn is_tuning(&self) -> bool {
        let tuning = self.0.tuning.lock().unwrap();
        tuning.as_ref().is_some_and(|t| t.wanted().is_some())
    }

    pub fn learn(&self, mine: Mine) {
        *self.0.mine.lock().unwrap() = mine;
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

/// „Dost“, „stačí“, „pšt“, „už nic“, „to je vše, děkuji“: konec rozhovoru.
pub fn is_goodbye(text: &str) -> bool {
    const POLITE: &[&str] = &[
        "jarvisi", "jarvis", "jarvise", "dekuji", "dekuju", "diki", "dik", "prosim", "uz", "tak",
        "ok", "okej", "dobre", "dobra", "no", "a", "ti", "te", "vam", "pro", "dnesek", "dnes",
        "zatim", "prozatim", "ted", "moc", "jo", "jasne", "super", "fajn", "hele", "uplne",
        "bohate", "ne",
    ];
    let words = normalize(text);
    let core: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !POLITE.contains(w))
        .collect();
    let core = core.join(" ");
    // Samotné „nic“ může být odpověď na otázku, „už nic“ a „ne, nic“ rozhovor končí.
    if ["nic", "nic vic"].contains(&core.as_str()) {
        return words.len() > 1;
    }
    [
        "dost",
        "to je dost",
        "staci",
        "to staci",
        "to mi staci",
        "staci mi to",
        "tohle staci",
        "to bi stacilo",
        "stacilo",
        "to je vse",
        "to je vsechno",
        "to bude vse",
        "to bude vsechno",
        "to bi bilo vse",
        "to bi bilo vsechno",
        "to je ode me vse",
        "to je ode me vsechno",
        "vse",
        "nic dalsiho",
        "nic nepotrebuji",
        "nic nepotrebuju",
        "nepotrebuji nic",
        "nepotrebuju nic",
        "nic nechci",
        "nechci nic",
        "konec",
        "koncime",
        "konec rozhovoru",
        "ukonci rozhovor",
        "konec poslouchani",
        "konec nahravani",
        "ukonci poslouchani",
        "ukonci nahravani",
        "prestan",
        "prestan poslouchat",
        "prestan nahravat",
        "muzes prestat poslouchat",
        "neposlouchej",
        "neposlouchej me",
        "nenahravej",
        "nech toho",
        "nechme toho",
        "nech to bit",
        "ticho",
        "klid",
        "mlc",
        "zmlkni",
        "bud zticha",
        "bud ticho",
        "na shledanou",
        "nashledanou",
        "sbohem",
        "dobrou noc",
    ]
    .contains(&core.as_str())
        || is_garbled_goodbye(text)
}

/// Krátké slovo bez souvislostí Hex komolí: „stačí“ píše i „Сточи“, „už nic“ jako „Ушниц“
/// nebo „Ušnec“ a „pšt“ jako „Psh“.
fn is_garbled_goodbye(text: &str) -> bool {
    if text.split_whitespace().count() > 2 {
        return false;
    }
    let sound = fold(&normalize(text).concat());
    if [
        "ps", "pst", "psh", "psht", "psit", "sh", "sht", "bisht", "bischt", "usnic", "uznit",
    ]
    .contains(&sound.as_str())
    {
        return true;
    }
    // Azbukou mluví jen přepis, smí se tedy lišit víc než slovo napsané česky.
    text.chars().any(|c| matches!(c, 'а'..='я' | 'А'..='Я'))
        && ["staci", "stoci", "dost", "usnic", "konic", "ticho"]
            .iter()
            .any(|w| strsim::osa_distance(&sound, w) <= 1)
}

/// Celá promluva jen syčí jako „pšt“ nebo „ššš“. Přepis z ní většinou neudělá nic.
///
/// `wide`: uživatel v doladění syčel jinak, než je obvyklé.
pub fn is_hiss(speech: &[f32], rate: u32, wide: bool) -> bool {
    let sound = if wide {
        1300.0..=12_000.0
    } else {
        2000.0..=9000.0
    };
    let frames: Vec<(f32, f32)> = speech
        .chunks_exact((rate as f32 * FRAME) as usize)
        .map(|f| {
            let crossings = f
                .windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count();
            (loudness(f), crossings as f32 / 2.0 / FRAME)
        })
        .collect();
    let peak = frames.iter().map(|f| f.0).fold(0.0, f32::max);
    let is_loud = |f: &(f32, f32)| f.0 > peak * 0.25;
    let (Some(first), Some(last)) = (
        frames.iter().position(is_loud),
        frames.iter().rposition(is_loud),
    ) else {
        return false;
    };
    let loud = frames.iter().filter(|f| is_loud(f)).count();
    // První a poslední úsek bývá syčením vyplněný jen zčásti, o jeho povaze nic neříká.
    let inside = frames.get(first + 1..last).unwrap_or_default();
    let inside: Vec<_> = inside.iter().filter(|f| is_loud(f)).collect();
    let hissing = inside.iter().filter(|f| sound.contains(&f.1)).count();
    // Psaní na klávesnici syčí taky, ale s mezerami.
    (if wide { 4..=60 } else { 5..=50 }).contains(&loud)
        && last - first < loud + 3
        && hissing > 1
        && hissing * 5 >= inside.len() * 4
}

/// Samotné citoslovce během rozhovoru není požadavek.
pub fn is_murmur(text: &str) -> bool {
    normalize(text).iter().all(|w| {
        [
            "hm", "hmm", "mhm", "ehm", "em", "eh", "aha", "ach", "jo", "no", "jasne", "ok", "okej",
            "uf", "hele", "tak", "a", "e",
        ]
        .contains(&w.as_str())
    })
}

/// „Počkej“, „moment“: Jarvis má jen zmlknout, myšlenka bude pokračovat.
pub fn is_hush(text: &str) -> bool {
    let words = normalize(text);
    let is_key = |w: &String| {
        [
            "pockej",
            "pockejte",
            "moment",
            "momentik",
            "chvilku",
            "chvilicku",
            "vydrz",
            "vydrzte",
            "sekundu",
            "vterinku",
        ]
        .contains(&w.as_str())
    };
    words.iter().any(is_key)
        && words.iter().all(|w| {
            is_key(w)
                || [
                    "jeste", "tak", "no", "prosim", "te", "ne", "jarvisi", "jarvis", "hele",
                ]
                .contains(&w.as_str())
        })
}

/// Navazuje věta na předchozí? „A taky bez masa“ ano, „kolik je hodin“ ne.
pub fn continues(text: &str) -> bool {
    normalize(text).first().is_some_and(|w| {
        [
            "a", "i", "ale", "nebo", "anebo", "protoze", "ze", "aby", "abi", "kdyz", "takze",
            "jenze", "jenom", "s", "bez", "podle", "vcetne", "plus", "hlavne", "treba", "taki",
            "take", "nejlepe",
        ]
        .contains(&w.as_str())
            || w.starts_with("kter")
    })
}

/// Končí věta tak, že ještě musí něco přijít? „Najdi mi recept na“
fn is_dangling(text: &str) -> bool {
    let end = text.trim_end();
    if [",", "...", "…", "-", "–", ":"]
        .iter()
        .any(|e| end.ends_with(e))
    {
        return true;
    }
    normalize(text).last().is_some_and(|w| {
        [
            "a",
            "i",
            "ale",
            "nebo",
            "anebo",
            "ze",
            "aby",
            "abi",
            "kdyz",
            "kdybi",
            "protoze",
            "jestli",
            "jestlize",
            "takze",
            "jenze",
            "v",
            "ve",
            "na",
            "do",
            "s",
            "z",
            "k",
            "ke",
            "o",
            "u",
            "od",
            "pri",
            "pod",
            "nad",
            "bez",
            "mezi",
            "podle",
            "pro",
            "jako",
            "treba",
            "tedi",
            "teda",
            "ehm",
            "em",
            "hm",
            "hmm",
            "muj",
            "moje",
            "moji",
            "nejaki",
            "nejakou",
            "nejake",
            "bich",
            "chtel",
            "potreboval",
        ]
        .contains(&w.as_str())
            || w.starts_with("kter")
    })
}

/// Jak dlouho ještě počkat, jestli nebude věta pokračovat. Jasný povel nečeká vůbec.
fn wait_after(text: &str, wait: Duration) -> Duration {
    if is_dangling(text) {
        return wait * 5 / 2;
    }
    let words = normalize(text);
    // „Chtěl bych…“, „přemýšlím, že…“ začínají myšlenku, i když je v nich sloveso povelu.
    let is_thought = words.iter().any(|w| {
        [
            "bich",
            "ze",
            "abi",
            "aby",
            "protoze",
            "ale",
            "jestli",
            "kdyz",
            "kdibi",
            "potrebuji",
            "potrebuju",
            "premislim",
            "mislim",
            "resim",
            "mam",
        ]
        .contains(&w.as_str())
            || w.starts_with("kter")
    });
    let is_done = text.trim_end().ends_with('?')
        || words.len() <= 2
        || words.len() <= 5 && crate::guard::is_question(text)
        || !is_thought && crate::guard::is_plain_command(text);
    if is_done { Duration::ZERO } else { wait }
}

/// Po jak dlouhém tichu je jisté, že promluva skončila.
fn pause_after(text: &str, listening: bool, asked: bool) -> f32 {
    let named = addressed(text);
    let order = match &named {
        Some(rest) => rest.as_str(),
        None if listening => text,
        None => return PAUSE,
    };
    // Po samotném jménu povel teprve přijde.
    if order.is_empty() {
        return PAUSE;
    }
    if is_goodbye(order) || is_hush(order) || is_whole(order) {
        return if asked { SOON } else { WHOLE };
    }
    let words = normalize(order);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    // Za číslem bývá jednotka a tahle slovesa mají za sebou libovolně dlouhý text.
    let is_open = words
        .last()
        .is_none_or(|w| w.chars().any(|c| c.is_ascii_digit()))
        || has(&[
            "napis", "zapis", "poznamen", "pripom", "najd", "hledej", "vihledej", "vigoogl",
            "rekni", "prelo", "pridej", "zkrat", "prepis", "pust", "prehra", "zahra", "hraj",
            "diktu", "naplanuj",
        ]);
    let is_clear = words.len() >= 2
        && !asked
        && !is_open
        && crate::guard::is_plain_command(order)
        && wait_after(order, Duration::from_secs(1)).is_zero()
        && !is_dangling(order);
    if is_clear { SOON } else { PAUSE }
}

/// Celé povely, které se už nijak nedoplňují.
fn is_whole(text: &str) -> bool {
    let words = normalize(text);
    let core: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| {
            ![
                "jarvisi", "jarvis", "prosim", "te", "mi", "tu", "ten", "tak",
            ]
            .contains(w)
        })
        .collect();
    [
        "kolik je hodin",
        "dalsi pisnicka",
        "dalsi pisnicku",
        "dalsi skladba",
        "dalsi skladbu",
        "predchozi pisnicka",
        "predchozi pisnicku",
        "predchozi skladba",
        "predchozi skladbu",
        "vipni zvuk",
        "zapni zvuk",
        "zastav hudbu",
        "pozastav hudbu",
    ]
    .contains(&core.join(" ").as_str())
}

/// Je to jen Jarvis sám z reproduktorů?
fn is_own_voice(heard: &str, said: &str) -> bool {
    let (heard_words, said) = (normalize(heard), normalize(said));
    let known = heard_words.iter().filter(|w| said.contains(w)).count();
    known * 10 >= heard_words.len() * 6 && !is_goodbye(heard) && !is_hush(heard)
}

/// Pozná, že uživatel mluví přes Jarvise.
///
/// Zesílení mezi reproduktory a mikrofonem nikdo nezná, proto se učí z toho, jak hlasitě se
/// Jarvisův hlas vrací. Kdo je zřetelně hlasitější, je uživatel. Se sluchátky se nevrací nic.
struct Overlap {
    size: usize,
    frame: Vec<f32>,
    /// Kolikrát tišší je Jarvis v mikrofonu, než jak byl přehraný.
    ratios: VecDeque<f32>,
    /// Poslední chvíle. Do odhadu jdou až potom, ať si ho uživatel sám nezvedne.
    recent: VecDeque<(Option<f32>, bool)>,
}

impl Overlap {
    const RECENT: usize = 12;
    const ENOUGH: usize = 9;
    const LEARNED: usize = 50;
    const REMEMBERED: usize = 300;
    /// O kolik musí být uživatel hlasitější než ozvěna. S 1,2 se ještě skutečný hlas sám
    /// nepřerušil, zbytek je rezerva.
    const MARGIN: f32 = 1.4;
    /// Tišší místo v Jarvisově řeči o zesílení nic neříká.
    const AUDIBLE: f32 = 0.01;

    fn new(rate: u32) -> Self {
        Self {
            size: (rate as f32 * FRAME) as usize,
            frame: Vec::new(),
            ratios: VecDeque::new(),
            recent: VecDeque::new(),
        }
    }

    /// `played`: jak hlasitě právě zní Jarvis, `floor`: od čeho je zvuk víc než hluk.
    fn push(&mut self, samples: &[f32], played: f32, floor: f32) -> bool {
        let mut found = false;
        for &sample in samples {
            self.frame.push(sample);
            if self.frame.len() == self.size {
                let level = loudness(&self.frame);
                self.frame.clear();
                found |= self.step(level, played, floor);
            }
        }
        found
    }

    fn step(&mut self, level: f32, played: f32, floor: f32) -> bool {
        let above = self
            .echo()
            .is_some_and(|echo| level > floor.max(echo * played * Self::MARGIN));
        let ratio = (played > Self::AUDIBLE).then(|| level / played);
        self.recent.push_back((ratio, above));
        if self.recent.len() > Self::RECENT
            && let Some((Some(ratio), _)) = self.recent.pop_front()
        {
            self.ratios.push_back(ratio);
            if self.ratios.len() > Self::REMEMBERED {
                self.ratios.pop_front();
            }
        }
        let found = self.recent.iter().filter(|(_, above)| *above).count() >= Self::ENOUGH;
        if found {
            self.recent.clear();
        }
        found
    }

    /// Nejsilnější běžná ozvěna. `None`, dokud toho Jarvis neřekl dost.
    fn echo(&self) -> Option<f32> {
        if self.ratios.len() < Self::LEARNED {
            return None;
        }
        let mut sorted: Vec<f32> = self.ratios.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        Some(sorted[sorted.len() * 9 / 10])
    }

    fn pause(&mut self) {
        self.frame.clear();
        self.recent.clear();
    }
}

fn loudness(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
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
    /// Brát jako „pšt“ i neobvyklé syčení.
    wide: bool,
    /// Nechat projít i krátký zvuk. Při doladění má uživatel vidět, že ho Jarvis slyšel.
    short: bool,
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
            wide: false,
            short: false,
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
        let level = loudness(frame);
        let is_loud = level > self.floor();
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
        let least = if self.short { SHORTEST / 2.0 } else { SHORTEST };
        // „Pšt“ je kratší než jiná slova.
        (self.loud >= least || is_hiss(&speech, self.rate as u32, self.wide)).then_some(speech)
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Od jaké hlasitosti je zvuk víc než hluk místnosti.
    fn floor(&self) -> f32 {
        QUIET.max(self.noise * 3.0)
    }

    /// Už je jisté, že to není jen klepnutí?
    fn is_speech(&self) -> bool {
        self.active && self.loud >= SHORTEST
    }

    /// Promluva začala až teď, předtím zněl jen Jarvis.
    fn restart(&mut self) {
        if !self.active {
            self.speech = self.before.drain(..).collect();
        }
        let keep = (self.rate * (BEFORE + FRAME * Overlap::RECENT as f32)) as usize;
        self.speech.drain(..self.speech.len().saturating_sub(keep));
        self.active = true;
        (self.loud, self.silent) = (SHORTEST, 0.0);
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
    let out = fold(&plain);
    for (from, to) in [("ia", "ja"), ("dza", "ja"), ("dja", "ja"), ("za", "ja")] {
        if let Some(rest) = out.strip_prefix(from) {
            return format!("{to}{rest}");
        }
    }
    out
}

/// Hlásky, které přepis plete, a zdvojená písmena splynou.
pub fn fold(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = if matches!(c, 'e' | 'y') { 'i' } else { c };
        if !out.ends_with(c) {
            out.push(c);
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
    // „Jarve“, „Yarbe“: takhle krátké jméno musí sedět přesně, jinak by jím bylo i „jarní“.
    if ["jarvi", "jarbi"].contains(&name) {
        return Some(0);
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
            // „Zarvi to sem“: se Z na začátku musí zbytek jména sedět přesně a být celý.
            let joined = joined.to_lowercase();
            let short = fold(&normalize(&joined).concat()) == "zarvi"
                && !joined.starts_with("žárv")
                && !joined.starts_with("žarve");
            (distance == 0 && !short || !joined.starts_with(['z', 'ž'])).then_some((distance, n))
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

/// Kdy zvuk zazněl a jaký byl.
type Sound = (Instant, Vec<f32>);

/// Vlastní nahrávka z mikrofonu, která po přepisu nikde nezůstane.
pub struct Recording {
    #[cfg(windows)]
    stream: cpal::Stream,
    #[cfg(windows)]
    rate: u32,
    #[cfg(windows)]
    sound: mpsc::Receiver<Sound>,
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
        let speech: Vec<f32> = self.sound.try_iter().flat_map(|(_, s)| s).collect();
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

/// Rozdělaná myšlenka: co už zaznělo a do kdy se čeká na pokračování.
struct Thought {
    text: String,
    named: bool,
    due: Instant,
}

/// Co je vidět z promluvy, než je jisté, že skončila.
struct Early {
    /// Kolik řeči v ní bylo. Když přibude další, přepis už neplatí.
    loud: f32,
    text: Option<String>,
    pause: f32,
}

/// Rozhoduje, které promluvy patří Jarvisovi.
struct Listener<F, T> {
    /// Přepis promluvy. `None`, když v ní nic není nebo patří někomu jinému.
    write: T,
    ear: Ear,
    on: F,
    segments: Segmenter,
    overlap: Overlap,
    since: Instant,
    /// Zněl během promluvy hlas Jarvise?
    echo: bool,
    /// Skočil uživatel Jarvisovi do řeči?
    barged: bool,
    was_speaking: bool,
    /// Dokdy Jarvis zvukům neustupuje.
    stubborn: Option<Instant>,
    thought: Option<Thought>,
    called: Option<Instant>,
    talk: Talk,
    /// Přepis pořízený už během ticha, a po jak dlouhém tichu promluva končí.
    early: Option<Early>,
    /// Kolikrát se rozdělaná promluva už přepsala.
    tries: u8,
    /// Kdy skončila poslední promluva a jak dlouho se pak přepisovala.
    spoken: Option<Spoken>,
    /// Vypisovat i to, co Jarvisovi nepatří. Jen pro zkoušení nahrávek.
    verbose: bool,
}

impl<F, T> Listener<F, T>
where
    F: FnMut(Voice) -> bool,
    T: FnMut(&[f32]) -> Option<String>,
{
    fn new(write: T, ear: Ear, rate: u32, start: Instant, on: F) -> Self {
        Self {
            write,
            ear,
            on,
            segments: Segmenter::new(rate),
            overlap: Overlap::new(rate),
            since: start,
            echo: false,
            barged: false,
            was_speaking: false,
            stubborn: None,
            thought: None,
            called: None,
            talk: Talk::default(),
            early: None,
            spoken: None,
            tries: 0,
            verbose: false,
        }
    }

    /// Zvuk zachycený v čase `at`. Vrátí `false`, když už nikdo neposlouchá.
    fn feed(&mut self, samples: &[f32], at: Instant) -> bool {
        let stage = self.ear.0.stage.clone();
        let speaking = self.ear.0.speaking.load(Ordering::Relaxed) && !stage.is_held();
        let asking = self.ear.0.asking.load(Ordering::Relaxed);
        let listening = self.ear.is_open() || self.is_expected();
        let was_active = self.segments.is_active();
        self.segments.short = self.ear.is_tuning();
        self.segments.wide = self.segments.short || self.ear.0.mine.lock().unwrap().wide_hiss;
        let mut done = self.segments.push(samples);
        // Jarvis domluvil: odpověď uživatele nesmí splynout s jeho hlasem. A když naopak
        // začal mluvit do věty uživatele, platí, co zaznělo do té doby.
        let cut_in = speaking && !self.was_speaking && was_active && listening && !self.echo;
        if done.is_none() && (self.echo && !speaking || cut_in) {
            done = self.segments.cut();
            if done.is_none() {
                self.echo = false;
            }
        }
        if done.is_none() && !speaking && !self.echo && self.is_over(listening) {
            done = self.segments.cut();
        }
        self.was_speaking = speaking;
        if self.segments.is_active() && !was_active {
            self.since = at;
            self.echo = speaking;
            (self.early, self.tries) = (None, 0);
        }
        self.echo |= speaking && self.segments.is_active();
        let yields = self.stubborn.is_none_or(|until| at > until);
        if speaking {
            let loud = self
                .overlap
                .push(samples, stage.loudness(at), self.segments.floor());
            if loud && done.is_none() && yields && !asking && self.ear.is_open() {
                self.segments.restart();
                (self.early, self.tries) = (None, 0);
                (self.echo, self.barged, self.since) = (false, true, at);
            }
        } else {
            self.overlap.pause();
        }

        if let Some(speech) = done {
            let echo = std::mem::take(&mut self.echo);
            let barged = std::mem::take(&mut self.barged);
            // Bez ticha na konci je přepis horší, platí tedy jen u povelu, který už ukončil.
            let early = self
                .early
                .take()
                .filter(|e| e.loud == self.segments.loud && e.pause < PAUSE);
            if self.ear.is_tuning() {
                if !echo && !barged {
                    let rate = self.segments.rate as u32;
                    let text = (self.write)(&speech);
                    self.ear
                        .change_tuning(|t| t.hear(&speech, rate, text, Instant::now()));
                }
                return true;
            }
            if self.verbose {
                println!("  konec po {:.2} s ticha", self.segments.silent);
            }
            if !echo && listening && yields {
                stage.hold(TRANSCRIPT);
            }
            let quiet = Duration::try_from_secs_f32(self.segments.silent).unwrap_or_default();
            let (ended, begun) = (at.checked_sub(quiet).unwrap_or(at), Instant::now());
            let heard = self.judge(&speech, early.and_then(|e| e.text), echo, barged, at);
            if heard.is_some() {
                self.spoken = Some(Spoken {
                    ended,
                    written: begun.elapsed(),
                });
            }
            if heard.is_none() && !echo {
                self.stubborn = Some(at + STUBBORN);
            }
            if heard.is_some_and(|(text, named)| !self.take(text, named, at)) {
                return false;
            }
            if self.thought.is_none() {
                stage.release();
            }
        }
        let is_users = self.segments.is_active() && !self.echo;
        if self.thought.is_some()
            || is_users
                && self.segments.is_speech()
                && (self.barged || listening && yields)
                && at.saturating_duration_since(self.since) < YIELD
        {
            stage.hold(Duration::from_millis(500));
        }
        if !self.segments.is_active()
            && let Some(thought) = self.thought.take_if(|t| at >= t.due)
        {
            stage.release();
            if !self.say(thought) {
                return false;
            }
        }
        let busy = self.ear.0.busy.load(Ordering::Relaxed) || self.thought.is_some();
        let patience = Duration::from_secs(self.ear.0.patience.load(Ordering::Relaxed));
        let open = self.talk.is_open(at, busy || is_users, patience);
        self.ear.0.open.store(open, Ordering::Relaxed);
        let called = |c: Instant| at.saturating_duration_since(c) > AFTER_CALL;
        if self.called.is_some_and(called) && !self.segments.is_active() {
            self.called = None;
            return (self.on)(Voice::Silence);
        }
        true
    }

    /// Skončila promluva dřív, než uplyne celá pauza? Přepíše ji už během ticha.
    fn is_over(&mut self, listening: bool) -> bool {
        let s = &self.segments;
        if !s.active || s.silent < GLANCE || self.ear.is_tuning() {
            return false;
        }
        if self.early.as_ref().is_none_or(|e| e.loud != s.loud) {
            // Cizí řeč v místnosti stojí nejvýš jeden přepis navíc.
            if self.tries >= if listening { 3 } else { 1 } {
                return false;
            }
            let is_long = s.speech.len() as f32 > LONG_TALK * s.rate;
            let wide = self.ear.0.mine.lock().unwrap().wide_hiss;
            let (text, pause) = if is_hiss(&s.speech, s.rate as u32, wide) {
                (None, if listening { WHOLE } else { PAUSE })
            } else if !s.is_speech() || !listening && is_long || self.ear.key_was_down(self.since) {
                (None, PAUSE)
            } else {
                self.tries += 1;
                // Během přepisu Jarvis mlčí, uživatel možná ještě nedomluvil.
                if listening {
                    self.ear.0.stage.hold(TRANSCRIPT);
                }
                let text = (self.write)(&s.speech).map(|t| self.ear.0.mine.lock().unwrap().fix(t));
                if listening {
                    self.ear.0.stage.hold(Duration::from_millis(500));
                }
                let asked = self.ear.0.expecting.load(Ordering::Relaxed);
                let pause = text
                    .as_ref()
                    .map_or(PAUSE, |t| pause_after(t, listening, asked));
                (text, pause)
            };
            self.early = Some(Early {
                loud: self.segments.loud,
                text,
                pause,
            });
        }
        let pause = self.early.as_ref().map_or(PAUSE, |e| e.pause);
        pause < PAUSE && self.segments.silent >= pause
    }

    /// Patří Jarvisovi i věta bez oslovení?
    fn is_expected(&self) -> bool {
        self.called.is_some()
            || self.thought.is_some()
            || self.ear.0.expecting.load(Ordering::Relaxed)
    }

    /// Co Jarvisovi z promluvy patří a jestli zaznělo jeho jméno.
    fn judge(
        &mut self,
        speech: &[f32],
        early: Option<String>,
        echo: bool,
        barged: bool,
        at: Instant,
    ) -> Option<(String, bool)> {
        if self.ear.key_was_down(self.since) {
            // Rozdělanou větu uživatel dopoví s klávesou.
            self.thought = None;
            return None;
        }
        let mine = self.ear.0.mine.lock().unwrap().clone();
        // Na otázku o svolení se odpovídá slovy.
        let listening = self.ear.is_open() || self.called.is_some() || self.thought.is_some();
        let asking = self.ear.0.asking.load(Ordering::Relaxed);
        if is_hiss(speech, self.segments.rate as u32, mine.wide_hiss) {
            return (listening && !echo && !asking).then(|| ("Pšt.".into(), false));
        }
        let text = match early {
            Some(text) => text,
            None => mine.fix((self.write)(speech)?),
        };
        if let Some(rest) = addressed(&text) {
            self.talk.start(at);
            return Some((rest, true));
        }
        // Vlastní hlas z reproduktorů nesmí nic povolit ani odpovědět.
        let own = echo || barged && is_own_voice(&text, &self.ear.0.stage.said());
        if !own && (self.is_expected() || self.ear.is_open() && !is_murmur(&text)) {
            return Some((text, false));
        }
        if self.verbose {
            println!("  (nechává být: {text})");
        }
        None
    }

    /// Připojí větu k rozdělané myšlence, nebo ji rovnou předá.
    fn take(&mut self, text: String, named: bool, at: Instant) -> bool {
        let wait = Duration::from_millis(self.ear.0.wait.load(Ordering::Relaxed));
        if let Some(thought) = &mut self.thought
            && (text.is_empty() || is_murmur(&text))
        {
            thought.due = at + wait * 2;
            return true;
        }
        if text.is_empty() {
            self.called = Some(at);
            return (self.on)(Voice::Called);
        }
        self.called = None;
        let goodbye = is_goodbye(&text);
        if goodbye {
            self.talk.stop();
            self.ear.0.open.store(false, Ordering::Relaxed);
        }
        let begun = self.thought.take().filter(|_| !named && !goodbye);
        if begun.is_none() && !(self.on)(Voice::KeyDown) {
            return false;
        }
        let (text, named) = match begun {
            Some(begun) => (join(&begun.text, &text), begun.named),
            None => (text, named),
        };
        let due = at + wait_after(&text, wait);
        let thought = Thought { text, named, due };
        if due > at && !goodbye {
            self.thought = Some(thought);
            return true;
        }
        self.say(thought)
    }

    fn say(&mut self, thought: Thought) -> bool {
        *self.ear.0.spoken.lock().unwrap() = self.spoken.take();
        (self.on)(if thought.named {
            Voice::Text(thought.text)
        } else {
            Voice::More(thought.text)
        })
    }
}

/// Spojí dvě části myšlenky. Tečku mezi ně dal jen přepis kvůli pauze.
pub fn join(first: &str, second: &str) -> String {
    let first = first.trim_end().trim_end_matches(['.', '…', '-', '–']);
    let mut letters = second.trim_start().chars();
    let second = match letters.next() {
        // Zkratka nebo název jako „VS Code“ zůstane, jak je.
        Some(c) if !letters.clone().next().is_some_and(char::is_uppercase) => {
            c.to_lowercase().chain(letters).collect()
        }
        _ => second.trim_start().to_string(),
    };
    format!("{first} {second}")
}

/// Přepis přes Hex. Větu, kterou si právě diktuje uživatel jinam, nechá být.
fn writer(hex: Hex, rate: u32) -> impl FnMut(&[f32]) -> Option<String> {
    let mut last_error = String::new();
    move |speech| {
        if hex.is_busy() {
            return None;
        }
        match transcribe(&hex, speech, rate) {
            Ok(text) => {
                last_error.clear();
                text
            }
            Err(e) => {
                let error = format!("{e:#}");
                if error != last_error {
                    crate::problem!("poslech: {error}");
                    last_error = error;
                }
                None
            }
        }
    }
}

/// Co by poslech udělal s nahrávkou. Pro vyzkoušení bez mikrofonu.
pub fn replay(hex: Hex, samples: &[f32], rate: u32, on: impl FnMut(Voice) -> bool) {
    let (ear, settings) = (Ear::default(), Settings::default());
    ear.update(Situation {
        patience: settings.rozhovor_sekund,
        wait: settings.wait(),
        ..Situation::default()
    });
    let start = Instant::now();
    let mut listener = Listener::new(writer(hex, rate), ear, rate, start, on);
    listener.verbose = true;
    let silence = vec![0.0; rate as usize * 5];
    for (i, part) in samples
        .chunks(rate as usize / 100)
        .chain(silence.chunks(rate as usize / 100))
        .enumerate()
    {
        listener.feed(part, start + Duration::from_millis(10) * i as u32);
    }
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
                    ear.learn(Mine::of(&store.get()));
                    let write = writer(hex.clone(), rate);
                    let mut listener =
                        Listener::new(write, ear.clone(), rate, Instant::now(), &mut on);
                    // Kanál se zavře, když mikrofon zmizí.
                    while store.get().poslouchat_osloveni {
                        match sound.recv_timeout(Duration::from_secs(3)) {
                            Ok((at, samples)) if listener.feed(&samples, at) => tuned(store, ear),
                            Ok(_) => return,
                            Err(_) => break,
                        }
                    }
                    // Co už zaznělo, se neztratí.
                    if let Some(thought) = listener.thought.take()
                        && !listener.say(thought)
                    {
                        return;
                    }
                    drop(stream);
                }
                Err(e) => {
                    let error = format!("{e:#}");
                    if error != last_error {
                        crate::problem!("mikrofon pro oslovení: {error}");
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

/// Uloží, co se naučilo dokončené doladění. Vypnuté okno ho ukončí po chvíli ticha.
fn tuned(store: &Store, ear: &Ear) {
    ear.change_tuning(|t| t.expire(Instant::now()));
    if store.is_anonymous() {
        return;
    }
    let Some(mine) = ear.tuning().and_then(|t| t.learned()) else {
        return;
    };
    if mine != *ear.0.mine.lock().unwrap() {
        ear.learn(mine.clone());
        if let Err(e) = store.change(|s| mine.save(s)) {
            crate::problem!("doladění hlasu nejde uložit: {e:#}");
        }
    }
}

#[cfg(not(windows))]
pub fn listen(_: &Hex, _: &Store, _: &Ear, _: impl FnMut(Voice) -> bool) {}

#[cfg(windows)]
fn microphone() -> anyhow::Result<(cpal::Stream, u32, mpsc::Receiver<Sound>)> {
    use anyhow::{Context, bail};
    use cpal::{
        ErrorKind, FromSample, SampleFormat, SizedSample,
        traits::{DeviceTrait, HostTrait, StreamTrait},
    };

    fn open<T: SizedSample>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
    ) -> anyhow::Result<(cpal::Stream, mpsc::Receiver<Sound>)>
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
                    let _ = sound.send((Instant::now(), mono));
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
            ("Jarve.", ""),
            ("Jarve, zesil.", "zesil"),
            ("Hej Jarvé, zesil.", "zesil"),
            ("Žárve, zesil.", "zesil"),
            ("Yarbe.", ""),
            ("Jarvíku, zesil.", "zesil"),
            ("Kolik je hodin Jarve?", "Kolik je hodin"),
            ("To je všechno, Jarvé.", "To je všechno"),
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
            "Jarní.",
            "Žárovka praskla.",
            "Kde je Jarda?",
            "Marve, kde jsi?",
            "Karle, pojď sem.",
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

    type Feed = Box<dyn FnMut(&[f32], Instant) -> bool>;

    /// Poslech, kterému se místo přepisu podstrčí připravené věty.
    struct Room {
        ear: Ear,
        stage: Stage,
        now: Situation,
        sentences: Arc<Mutex<VecDeque<&'static str>>>,
        clock: Instant,
        heard: Arc<Mutex<Vec<String>>>,
        feed: Feed,
    }

    impl Room {
        fn new(sentences: &[&'static str]) -> Self {
            let stage = Stage::default();
            let ear = Ear::new(stage.clone());
            let sentences = Arc::new(Mutex::new(sentences.iter().copied().collect()));
            let heard = Arc::new(Mutex::new(Vec::new()));
            let (queue, log): (Arc<Mutex<VecDeque<&str>>>, _) =
                (Arc::clone(&sentences), Arc::clone(&heard));
            // Celá věta se po dřívějším přepisu přepíše znovu a vyjde z ní totéž.
            let mut last = (0, "");
            let write = move |speech: &[f32]| {
                let silence = speech.iter().rev().take_while(|s| s.abs() < 0.01).count();
                let loud = speech.iter().filter(|s| s.abs() > 0.01).count();
                let is_whole = silence > 16000 * 6 / 10;
                if !(is_whole && last.0 == loud) {
                    last.1 = queue.lock().unwrap().pop_front().unwrap_or("");
                }
                last.0 = if is_whole { 0 } else { loud };
                (!last.1.is_empty()).then(|| last.1.to_string())
            };
            let on = move |voice| {
                log.lock().unwrap().push(match voice {
                    Voice::KeyDown => "ticho".into(),
                    Voice::Called => "volá".into(),
                    Voice::Text(text) => format!("povel: {text}"),
                    Voice::More(text) => format!("dál: {text}"),
                    _ => return true,
                });
                true
            };
            let clock = Instant::now();
            let mut listener = Listener::new(write, ear.clone(), 16000, clock, on);
            let now = Situation {
                patience: 30,
                wait: Duration::from_secs(1),
                ..Situation::default()
            };
            ear.update(now);
            Self {
                ear,
                stage,
                now,
                sentences,
                clock,
                heard,
                feed: Box::new(move |samples, at| listener.feed(samples, at)),
            }
        }

        fn sound(&mut self, seconds: f32, level: f32) {
            for part in tone(seconds, level).chunks(160) {
                self.clock += Duration::from_millis(10);
                assert!((self.feed)(part, self.clock));
            }
        }

        fn heard(&self) -> Vec<String> {
            std::mem::take(&mut *self.heard.lock().unwrap())
        }

        /// Jarvis mluví a mikrofon ho slyší s danou hlasitostí.
        fn jarvis_speaks(&mut self, text: &str) {
            let levels = vec![0.2; 2000];
            self.stage.begin(text, levels, self.clock);
            (self.now.speaking, self.now.busy) = (true, true);
            self.ear.update(self.now);
        }
    }

    #[test]
    fn pause_does_not_end_the_thought() {
        let mut room = Room::new(&[
            "Jarvisi, chtěl bych najít recept na",
            "Guláš, který bude hotový do hodiny.",
            "Ehm.",
            "A bez masa.",
            "Zesil hudbu.",
        ]);
        room.sound(1.0, 0.0005);
        room.sound(1.0, 0.1);
        // Věta končí předložkou, čeká se déle.
        room.sound(2.5, 0.0005);
        assert_eq!(room.heard(), ["ticho"]);
        assert!(room.ear.is_user_talking());
        room.sound(1.0, 0.1);
        room.sound(1.2, 0.0005);
        room.sound(0.5, 0.1);
        room.sound(1.5, 0.0005);
        room.sound(0.6, 0.1);
        assert!(room.heard().is_empty());
        room.sound(2.0, 0.0005);
        assert_eq!(
            room.heard(),
            ["povel: chtěl bych najít recept na guláš, který bude hotový do hodiny a bez masa."]
        );
        // Jasný povel nečeká.
        room.sound(0.8, 0.1);
        room.sound(0.8, 0.0005);
        assert_eq!(room.heard(), ["ticho", "dál: Zesil hudbu."]);
        assert!(!room.ear.is_user_talking());
    }

    #[test]
    fn clear_orders_end_sooner() {
        // Po jakém tichu Jarvis zareaguje, když rozhovor už běží.
        let after = |text: &'static str| {
            let mut room = Room::new(&["Jarvisi, kolik je hodin?", text]);
            room.sound(1.0, 0.0005);
            room.sound(1.0, 0.1);
            room.sound(1.0, 0.0005);
            assert_eq!(room.heard().len(), 2);
            room.sound(1.0, 0.1);
            let mut silence = 0.0;
            while room.heard().is_empty() {
                room.sound(0.01, 0.0005);
                silence += 0.01;
                assert!(silence < 3.0, "{text}");
            }
            silence
        };
        for (text, least, most) in [
            ("Stačí.", 0.38, 0.45),
            ("Další písničku.", 0.38, 0.45),
            ("Otevři Discord.", 0.48, 0.55),
            // Za tímhle ještě něco bývá.
            ("Zesil zvuk na 50", 0.68, 0.75),
            ("Najdi recept.", 0.68, 0.75),
            ("Pusť hudbu.", 0.68, 0.75),
            ("Připomeň mi schůzku.", 0.68, 0.75),
            ("Otevři složku na", 0.68, 0.75),
        ] {
            let silence = after(text);
            assert!((least..most).contains(&silence), "{text}: {silence}");
        }
    }

    #[test]
    fn early_transcript_never_outlives_its_sentence() {
        // Uživatel po krátké odmlce pokračuje: platí až přepis celé věty.
        let mut room = Room::new(&["Jarvisi, otevři", "Jarvisi, otevři Discord.", "Zavři ho."]);
        room.sound(1.0, 0.0005);
        room.sound(0.6, 0.1);
        room.sound(0.45, 0.0005);
        assert!(room.heard().is_empty());
        room.sound(0.6, 0.1);
        room.sound(1.0, 0.0005);
        assert_eq!(room.heard(), ["ticho", "povel: otevři Discord"]);
        // Stejně dlouhá další promluva nedostane přepis té předchozí.
        room.sound(1.2, 0.1);
        room.sound(2.0, 0.0005);
        assert_eq!(room.heard(), ["ticho", "dál: Zavři ho."]);
        // Řeč, která Jarvisovi nepatří, se přepíše nejvýš jednou navíc.
        let mut room = Room::new(&["a", "b", "c", "d", "e"]);
        room.sound(1.0, 0.0005);
        for _ in 0..4 {
            room.sound(0.6, 0.1);
            room.sound(0.45, 0.0005);
        }
        room.sound(1.0, 0.0005);
        assert_eq!(room.sentences.lock().unwrap().len(), 3);
        assert!(room.heard().is_empty());
    }

    #[test]
    fn consent_waits_for_the_whole_answer() {
        assert_eq!(pause_after("Ano.", true, true), PAUSE);
        assert_eq!(pause_after("Otevři Discord.", true, true), PAUSE);
        assert_eq!(pause_after("Otevři Discord.", false, false), PAUSE);
        assert_eq!(pause_after("Jarvisi.", false, false), PAUSE);
    }

    #[test]
    fn tuning_takes_everything_for_itself() {
        let mut room = Room::new(&[
            "Tarviso.",
            "Jarvisi, vypni počítač.",
            "Tarviso, kolik je hodin?",
        ]);
        room.ear.tune();
        room.sound(1.0, 0.0005);
        for _ in 0..2 {
            room.sound(0.6, 0.1);
            room.sound(1.0, 0.0005);
        }
        assert!(room.heard().is_empty() && !room.ear.is_open());
        room.ear.change_tuning(Tuning::stop);
        let store = Store::in_memory();
        tuned(&store, &room.ear);
        assert_eq!(store.get().muj_hlas.len(), 1);
        room.sound(0.8, 0.1);
        room.sound(1.0, 0.0005);
        assert_eq!(room.heard(), ["ticho", "povel: kolik je hodin?"]);
        // V anonymním režimu se nic neuloží.
        let hidden = Store::in_memory();
        hidden.set_anonymous(true);
        tuned(&hidden, &room.ear);
        assert!(hidden.get().muj_hlas.is_empty());
    }

    /// Doladění na nahrávkách: `JARVIS_DOLADENI` je složka, v ní `doladeni-*.wav` se slovy
    /// v daném pořadí a `rec-*.wav` s běžnou řečí, na kterou Jarvis reagovat nemá.
    #[test]
    #[ignore = "potřebuje Hex a nahrávky"]
    fn tuning_on_recordings() {
        let dir = PathBuf::from(std::env::var("JARVIS_DOLADENI").unwrap());
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        files.sort();
        let named = |start: &str| {
            let is_named =
                |f: &&PathBuf| f.file_name().unwrap().to_str().unwrap().starts_with(start);
            files.iter().filter(is_named).collect::<Vec<_>>()
        };
        let play = |file: &PathBuf, ear: &Ear, on: &mut dyn FnMut(Voice) -> bool| {
            let bytes = std::fs::read(file).unwrap();
            let rate = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
            let sound: Vec<f32> = bytes[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                .collect();
            let start = Instant::now();
            let mut listener =
                Listener::new(writer(Hex::new(None), rate), ear.clone(), rate, start, on);
            for (i, part) in sound.chunks(rate as usize / 100).enumerate() {
                listener.feed(part, start + Duration::from_millis(10) * i as u32);
            }
        };
        for file in named("rec-") {
            let bytes = std::fs::read(file).unwrap();
            let rate = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
            let samples = bytes[44..].as_chunks::<2>().0.iter();
            let sound: Vec<f32> = samples
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                .collect();
            let mut segments = Segmenter::new(rate);
            segments.wide = true;
            let all: Vec<_> = sound.chunks(160).filter_map(|p| segments.push(p)).collect();
            let count = |wide| all.iter().filter(|s| is_hiss(s, rate, wide)).count();
            println!(
                "{} promluv, pšt {} běžně, {} volněji",
                all.len(),
                count(false),
                count(true)
            );
        }
        for file in named("doladeni-") {
            let ear = Ear::default();
            ear.tune();
            play(file, &ear, &mut |_| panic!("doladění nesmí nic spustit"));
            let mut tuning = ear.tuning().unwrap();
            println!("{}", file.display());
            for (say, heard) in &tuning.results {
                println!("  {say}: {heard:?}");
            }
            tuning.stop();
            let mine = tuning.learned().unwrap();
            println!("  naučeno: {mine:?}");
            for file in named("rec-") {
                let ear = Ear::default();
                ear.learn(mine.clone());
                play(file, &ear, &mut |v| {
                    println!("  FALEŠNĚ {}: {v:?}", file.display());
                    true
                });
            }
        }
    }

    #[test]
    fn user_can_talk_over_jarvis() {
        // Mikrofon slyší Jarvise tiše ve sluchátkách, nebo hlasitě z reproduktorů.
        for echo in [0.0005, 0.03] {
            let mut room = Room::new(&["Jarvisi, jak se vaří guláš?", "To mi stačí krátce."]);
            room.sound(1.0, 0.0005);
            room.sound(1.0, 0.1);
            room.sound(1.0, 0.0005);
            assert_eq!(room.heard().len(), 2);
            room.jarvis_speaks("Guláš se vaří dlouho, nejdřív osmahněte cibuli.");
            room.sound(5.0, echo);
            assert!(!room.ear.is_user_talking(), "{echo}");
            assert!(room.heard().is_empty());
            room.sound(0.6, 0.15);
            assert!(room.ear.is_user_talking(), "{echo}");
            room.sound(0.6, 0.15);
            room.sound(2.0, 0.0005);
            assert_eq!(
                room.heard(),
                ["ticho", "dál: To mi stačí krátce."],
                "{echo}"
            );
        }
    }

    /// Skutečné hlasy: `JARVIS_ZVUK` je složka s jarvis.wav a uzivatel.wav (16 bitů, mono).
    #[test]
    #[ignore = "potřebuje nahrávky"]
    fn real_voices_are_told_apart() {
        let dir = PathBuf::from(std::env::var("JARVIS_ZVUK").unwrap());
        let load = |name: &str| {
            let data = std::fs::read(dir.join(name)).unwrap();
            let rate = u32::from_le_bytes(data[24..28].try_into().unwrap());
            let samples: Vec<f32> = data[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                .collect();
            (samples, rate)
        };
        let ((jarvis, rate), (user, _)) = (load("jarvis.wav"), load("uzivatel.wav"));
        let levels: Vec<f32> = jarvis
            .chunks((rate as f32 * FRAME) as usize)
            .map(loudness)
            .collect();
        let second = rate as usize;
        for echo in [0.1, 0.3, 0.6, 1.0] {
            for (loud, after) in [(0.0, 0), (0.3, 4), (0.3, 7), (1.0, 4), (1.0, 7)] {
                let (stage, start) = (Stage::default(), Instant::now());
                stage.begin("", levels.clone(), start);
                let mut overlap = Overlap::new(rate);
                let mut segments = Segmenter::new(rate);
                // Místnost má ozvěnu zpožděnou o 120 ms, s dozvukem a slabým šumem.
                let mut found = Vec::new();
                let mut heard = Vec::new();
                for i in 0..jarvis.len() {
                    let back =
                        |ms: usize| i.checked_sub(second * ms / 1000).map_or(0.0, |i| jarvis[i]);
                    let room = back(120) + 0.4 * back(165) + 0.2 * back(240);
                    let noise = ((i * 7919 % 1000) as f32 / 1000.0 - 0.5) * 0.002;
                    let said = i
                        .checked_sub(after * second)
                        .and_then(|i| user.get(i))
                        .unwrap_or(&0.0);
                    heard.push(room * echo + said * loud + noise);
                }
                for (n, part) in heard.chunks(second / 100).enumerate() {
                    segments.push(part);
                    let at = start + Duration::from_millis(10) * n as u32;
                    if overlap.push(part, stage.loudness(at), segments.floor()) {
                        found.push(n as f32 / 100.0);
                    }
                }
                println!("ozvěna {echo}, uživatel {loud} v {after} s: {found:?}");
                if loud == 0.0 {
                    assert!(found.is_empty(), "Jarvis přerušil sám sebe");
                }
            }
        }
    }

    #[test]
    fn jarvis_does_not_interrupt_himself() {
        let mut room = Room::new(&[
            "Jarvisi, jak se vaří guláš?",
            "osmahněte cibuli",
            "",
            "Ano.",
        ]);
        room.sound(1.0, 0.0005);
        room.sound(1.0, 0.1);
        room.sound(1.0, 0.0005);
        room.heard();
        room.jarvis_speaks("Guláš se vaří dlouho, nejdřív osmahněte cibuli.");
        room.sound(5.0, 0.03);
        // Někdo zesílil reproduktory: Jarvis se zarazí, pozná se a mluví dál.
        room.sound(1.0, 0.2);
        room.sound(1.0, 0.0005);
        assert!(room.heard().is_empty());
        assert!(!room.ear.is_user_talking());
        // Zakašlání ho hned potom nezastaví.
        room.sound(0.6, 0.3);
        assert!(!room.ear.is_user_talking());
        room.sound(6.0, 0.03);
        room.sentences.lock().unwrap().retain(|s| *s == "Ano.");

        // Do otázky o svolení skočit nejde, „ano“ by mohlo zaznít z reproduktorů.
        room.now.asking = true;
        room.jarvis_speaks("Mám to smazat? Řekněte ano, nebo ne.");
        room.sound(1.0, 0.3);
        assert!(!room.ear.is_user_talking());
        room.sound(1.0, 0.0005);
        assert!(room.heard().is_empty());
    }

    #[test]
    fn unfinished_sentences_wait_longer() {
        let second = Duration::from_secs(1);
        for (text, wait) in [
            ("Zesil hudbu.", 0),
            ("Kolik je v Praze zítra odpoledne stupňů?", 0),
            ("Ano.", 0),
            ("Nastav časovač na deset minut.", 0),
            ("Přemýšlím, že bych jel v létě do Itálie.", 1000),
            ("Chtěl bych najít receptná.", 1000),
            ("Ale nevím, jestli autem.", 1000),
            ("Jak se vaří guláš", 0),
            ("Najdi mi recept na", 2500),
            ("Potřebuju poradit s dárkem pro mámu, která...", 2500),
        ] {
            let expected = Duration::from_millis(wait);
            assert_eq!(wait_after(text, second), expected, "{text}");
            assert_eq!(wait_after(text, Duration::ZERO), Duration::ZERO);
        }
        assert_eq!(
            join("Najdi mi recept na.", "Guláš."),
            "Najdi mi recept na guláš."
        );
        assert_eq!(join("Otevři", "VS Code."), "Otevři VS Code.");
        assert!(is_hush("Počkej, moment.") && !is_hush("Počkej na mě u auta."));
        assert!(continues("A taky bez masa.") && !continues("Kolik je hodin?"));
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
            "Pšt!",
            "Pššššt.",
            "Už nic.",
            "Ne, už nic, díky.",
            "Ne, děkuji, nic.",
            "Dost, Jarve.",
            "Už dost.",
            "To mi stačí.",
            "Nech toho.",
            "Ticho!",
            "Přestaň.",
            // Takhle to opravdu napsal Hex.
            "Сточи.",
            "Сточей.",
            "Тачи.",
            "Ушниц.",
            "Пушнец.",
            "Ušnec.",
            "Už niet.",
            "Psh.",
            "Bischt.",
        ] {
            assert!(is_goodbye(text), "{text}");
        }
        for text in [
            "Díky.",
            "Stačí mi pět minut.",
            "Kolik je hodin?",
            "To je dost drahé.",
            "Nic.",
            "Ne, děkuji.",
            "Nic mi neříkej o počasí.",
            "Starý.",
            "Přestaň hrát.",
            "Ticho po pěšině je film?",
            "Konec filmu mi prozraď.",
            "Звук.",
            "",
        ] {
            assert!(!is_goodbye(text), "{text}");
        }
        assert!(is_murmur("Hmm, no jo."));
        assert!(!is_murmur("No tak kolik?"));
    }

    /// Šum s těžištěm kolem `pitch` Hz, jaký dělá „š“.
    fn hiss(seconds: f32, pitch: f32, level: f32) -> Vec<f32> {
        let turn = std::f32::consts::TAU * pitch / 16000.0;
        let (mut a, mut b, mut seed) = (0.0f32, 0.0f32, 1u32);
        (0..(seconds * 16000.0) as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 16) as f32 / 65536.0 - 0.5;
                (a, b) = (noise + 1.6 * turn.cos() * a - 0.64 * b, a);
                a * level
            })
            .collect()
    }

    #[test]
    fn hush_sound_ends_the_conversation() {
        let quiet = || tone(0.7, 0.0005);
        let with = |sound: Vec<f32>| [quiet(), sound, quiet()].concat();
        assert!(is_hiss(&with(hiss(0.4, 3500.0, 0.1)), 16000, false));
        assert!(is_hiss(&with(hiss(1.0, 5000.0, 0.02)), 16000, false));
        // Klepnutí, hlas, hučení a dlouhé syčení nejsou „pšt“.
        assert!(!is_hiss(&with(hiss(0.08, 3500.0, 0.3)), 16000, false));
        let click = || [hiss(0.04, 3500.0, 0.3), tone(0.1, 0.0005)].concat();
        let typing: Vec<f32> = (0..12).flat_map(|_| click()).collect();
        assert!(!is_hiss(&with(typing), 16000, false));
        assert!(!is_hiss(&quiet(), 16000, false) && !is_hiss(&[], 16000, false));
        assert!(!is_hiss(&with(tone(0.5, 0.1)), 16000, false));
        assert!(!is_hiss(&with(hiss(0.6, 400.0, 0.1)), 16000, false));
        assert!(!is_hiss(&with(hiss(3.0, 3500.0, 0.1)), 16000, false));

        let mut room = Room::new(&["Jarvisi, kolik je hodin?", "Zesil hudbu."]);
        let play = |room: &mut Room, sound: Vec<f32>| {
            for part in sound.chunks(160) {
                room.clock += Duration::from_millis(10);
                assert!((room.feed)(part, room.clock));
            }
        };
        // Bez rozhovoru syčení nic neznamená.
        play(&mut room, tone(1.0, 0.0005));
        assert!(!room.ear.is_open());
        room.sound(1.0, 0.1);
        room.sound(1.0, 0.0005);
        room.heard();
        assert!(room.ear.is_open());
        play(&mut room, hiss(0.2, 3500.0, 0.1));
        room.sound(1.0, 0.0005);
        assert_eq!(room.heard(), ["ticho", "dál: Pšt."]);
        assert!(!room.ear.is_open());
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
