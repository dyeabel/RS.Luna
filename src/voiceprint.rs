//! Pozná, jestli mluví uživatel, nebo někdo jiný.
//!
//! Model `WeSpeaker` (`ResNet34`) udělá z věty 256 čísel, kterými se hlasy liší. Slova ani zvuk se
//! z nich zpátky složit nedají. Počítá se jen na procesoru a zvuk se hned zahodí.

use std::{
    f32::consts::PI,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use ort::{session::Session, value::Tensor};
use serde::{Deserialize, Serialize};

use crate::reply::{Later, Text};

/// Model zná jen tuhle frekvenci.
const RATE: usize = 16_000;
const WINDOW: usize = 400;
const STEP: usize = 160;
const SPECTRUM: usize = 512;
const BANDS: usize = 80;
/// Tišší úsek než tahle část nejhlasitějšího je mezera a hlas nepopisuje.
const SILENT: f32 = 0.05;

/// Pod tímhle jménem je otisk v databázi.
pub const LIST: &str = "hlas";
/// Věty, které uživatel přečte. Dohromady v nich zazní skoro všechny hlásky.
const SENTENCES: &[Text] = &[
    Text(
        "Dneska ráno svítilo slunce, tak jsme šli na dlouhou procházku kolem řeky.",
        "This morning the sun was shining, so we went for a long walk along the river.",
    ),
    Text(
        "Prosím tě, najdi mi na internetu recept na svíčkovou a pošli ho do telefonu.",
        "Please find me a recipe for roast beef on the internet and send it to my phone.",
    ),
    Text(
        "Zítra odpoledne mám schůzku, připomeň mi, ať vyrazím o půl hodiny dřív.",
        "I have a meeting tomorrow afternoon, remind me to leave half an hour early.",
    ),
    Text(
        "Při práci mi hraje hudba, ale nesmí být moc nahlas.",
        "I like to have music playing while I work, but it must not be too loud.",
    ),
    Text(
        "Příští týden pojedeme na hory, jestli tam bude ležet dost sněhu.",
        "Next week we are going to the mountains, if there is enough snow up there.",
    ),
    Text(
        "Zavři prohlížeč, ulož rozdělaný dokument a potom vypni monitor.",
        "Close the browser, save the unfinished document and then turn off the screen.",
    ),
];
/// Kratší čtení hlas dost nepopíše.
const ENOUGH: f32 = 1.5;
/// Věty jednoho člověka se při čtení liší méně než takhle.
const SAME: f32 = 0.45;
/// Po takové době ticha čtení skončí samo.
const LIMIT: Duration = Duration::from_secs(60);

/// Komu věta patří. Pořadí je od nejmenší jistoty, že uživateli.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Whose {
    Other,
    /// Věta je moc krátká nebo je podobnost na hraně.
    Unsure,
    Owner,
}

/// Hlas uživatele. Ukládá se jen do zašifrované databáze.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Owner {
    otisk: Vec<f32>,
    /// Jak podobné si bývají jeho vlastní věty. Záleží i na mikrofonu a místnosti.
    obvykle: f32,
}

impl Owner {
    fn of(prints: &[Print]) -> Self {
        let voices = || prints.iter().map(|p| p.voice.as_slice());
        let alike = (0..prints.len()).map(|i| {
            let rest = voices().enumerate().filter(|(j, _)| *j != i);
            likeness(&common(rest.map(|(_, v)| v)), &prints[i].voice)
        });
        Self {
            otisk: common(voices()),
            obvykle: (alike.sum::<f32>() / prints.len() as f32).clamp(0.55, 0.9),
        }
    }

    /// Komu věta patří a jak moc se hlasu podobá, od 0 do 1.
    pub fn judge(&self, print: &Print) -> (Whose, f32) {
        // Naměřeno na umělých hlasech: délka řeči, od kolika je to uživatel a do kolika cizí.
        const POINTS: [(f32, f32, f32); 3] = [(0.7, 0.62, 0.2), (1.3, 0.66, 0.5), (2.3, 0.75, 0.6)];
        let score = likeness(&self.otisk, &print.voice) / self.obvykle;
        let s = print.seconds.clamp(POINTS[0].0, POINTS[2].0);
        let i = usize::from(s > POINTS[1].0);
        let (a, b) = (POINTS[i], POINTS[i + 1]);
        let part = (s - a.0) / (b.0 - a.0);
        let (own, other) = (a.1 + (b.1 - a.1) * part, a.2 + (b.2 - a.2) * part);
        let whose = if print.seconds < POINTS[0].0 {
            Whose::Unsure
        } else if score >= own {
            Whose::Owner
        } else if score < other {
            Whose::Other
        } else {
            Whose::Unsure
        };
        (whose, score.clamp(0.0, 1.0))
    }
}

/// Průběh čtení, ze kterého otisk vznikne.
#[derive(Clone)]
pub struct Reading {
    prints: Vec<Print>,
    /// Proč se poslední věta nepočítala. Vzniká na vlákně poslechu, řeč se pozná až v okně.
    pub trouble: Option<Later>,
    active: Instant,
}

impl Reading {
    pub fn new(now: Instant) -> Self {
        Self {
            prints: Vec::new(),
            trouble: None,
            active: now,
        }
    }

    pub fn total() -> usize {
        SENTENCES.len()
    }

    /// Kolik vět už je přečtených.
    pub fn at(&self) -> usize {
        self.prints.len()
    }

    /// Co má uživatel přečíst teď. `None`, když je hotovo.
    pub fn wanted(&self) -> Option<&'static str> {
        SENTENCES.get(self.at()).map(Text::now)
    }

    pub fn silent(&self) -> Duration {
        self.active.elapsed()
    }

    pub fn is_abandoned(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.active) > LIMIT
    }

    /// `print`: chyba znamená, že nejde spustit model. Za tu uživatel nemůže.
    /// Vrátí `true`, když řeči bylo málo a má se k ní přidat další kus.
    pub fn hear(&mut self, print: Result<Option<Print>>, now: Instant) -> bool {
        self.active = now;
        let print = match print {
            Ok(print) => print,
            Err(e) => {
                self.trouble = Some(Later::new(|| {
                    crate::say!(
                        "Vaše věta je v pořádku, ale poznávání hlasu nefunguje: {e:#}",
                        "Your sentence is fine, but voice recognition does not work: {e:#}"
                    )
                }));
                return false;
            }
        };
        let seconds = print.as_ref().map_or(0.0, |p| p.seconds);
        let Some(print) = print.filter(|_| seconds >= ENOUGH) else {
            let heard = format!("{seconds:.1}");
            self.trouble = Some(Later::new(|| {
                let czech = heard.replace('.', ",");
                // jiné údaje: česky s desetinnou čárkou
                crate::say!(
                    "Zatím jsem slyšela jen {czech} s řeči. Pokračujte, nebo větu přečtěte znovu a blíž k mikrofonu.",
                    "So far I have heard only {heard} s of speech. Continue, or read the sentence again and closer to the microphone."
                )
            }));
            return true;
        };
        let so_far = common(self.prints.iter().map(|p| p.voice.as_slice()));
        if !self.prints.is_empty() && likeness(&so_far, &print.voice) < SAME {
            const UNLIKE: Text = Text(
                "Tahle věta zněla jinak než ty předchozí. Přečtěte ji prosím znovu.",
                "This sentence sounded different from the previous ones. Please read it again.",
            );
            self.trouble = Some(Later::new(|| UNLIKE.now().into()));
            return false;
        }
        self.trouble = None;
        self.prints.push(print);
        false
    }

    pub fn owner(&self) -> Option<Owner> {
        self.wanted().is_none().then(|| Owner::of(&self.prints))
    }
}

pub struct Model {
    session: Session,
    window: Vec<f32>,
    bands: Vec<Vec<(usize, f32)>>,
}

/// Otisk jedné věty a z kolika sekund řeči vznikl.
#[derive(Debug, Clone)]
pub struct Print {
    pub voice: Vec<f32>,
    pub seconds: f32,
}

impl Model {
    /// `library`: složka, ve které je `onnxruntime.dll`.
    pub fn load(file: &Path, library: &Path) -> Result<Self> {
        ensure!(
            file.is_file(),
            Later::new(|| crate::say!("chybí {}", "{} is missing", file.display()))
        );
        let environment = crate::supertonic::environment(library)?;
        let session = Session::builder(&environment)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(2)
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(file)
            .map_err(|e| anyhow!("{}: {e}", file.display()))?;
        let window = (0..WINDOW)
            .map(|i| 0.54 - 0.46 * (2.0 * PI * i as f32 / (WINDOW - 1) as f32).cos())
            .collect();
        Ok(Self {
            session,
            window,
            bands: bands(),
        })
    }

    /// `None`, když v nahrávce skoro nic není.
    pub fn print(&mut self, speech: &[f32], rate: u32) -> Result<Option<Print>> {
        let speech = resample(speech, rate as usize);
        let frames = self.features(&speech);
        if frames.len() < 20 {
            return Ok(None);
        }
        let seconds = (frames.len() * STEP) as f32 / RATE as f32;
        let shape = vec![1, frames.len(), BANDS];
        let input = Tensor::from_array((shape, frames.concat())).map_err(|e| anyhow!("{e}"))?;
        let out = self
            .session
            .run(ort::inputs!["feats" => input])
            .map_err(|e| anyhow!("{e}"))?;
        let (_, voice) = out
            .get("embs")
            .context(Later::new(|| {
                crate::say!("model nevrátil otisk", "the model returned no embedding")
            }))?
            .try_extract_tensor::<f32>()
            .map_err(|e| anyhow!("{e}"))?;
        Ok(Some(Print {
            voice: unit(voice.to_vec()),
            seconds,
        }))
    }

    /// Hlasitost v 80 pásmech po setinách sekundy, stejně jako při učení modelu (Kaldi fbank).
    fn features(&self, speech: &[f32]) -> Vec<Vec<f32>> {
        let level = |f: &[f32]| (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt();
        let peak = speech.windows(WINDOW).step_by(STEP).map(level);
        let floor = peak.fold(0.0, f32::max) * SILENT;
        let mut frames: Vec<Vec<f32>> = speech
            .windows(WINDOW)
            .step_by(STEP)
            .filter(|f| level(f) > floor)
            .map(|f| self.frame(f))
            .collect();
        let count = frames.len().max(1) as f32;
        for band in 0..BANDS {
            let mean = frames.iter().map(|f| f[band]).sum::<f32>() / count;
            for frame in &mut frames {
                frame[band] -= mean;
            }
        }
        frames
    }

    fn frame(&self, samples: &[f32]) -> Vec<f32> {
        let mean = samples.iter().sum::<f32>() / WINDOW as f32;
        let at = |i: usize| (samples[i] - mean) * 32768.0;
        let mut re = vec![0.0; SPECTRUM];
        let mut im = vec![0.0; SPECTRUM];
        for (i, (re, w)) in re.iter_mut().zip(&self.window).enumerate() {
            *re = (at(i) - 0.97 * at(i.saturating_sub(1))) * w;
        }
        fourier(&mut re, &mut im);
        self.bands
            .iter()
            .map(|band| {
                let power = band
                    .iter()
                    .map(|&(i, w)| w * (re[i] * re[i] + im[i] * im[i]));
                power.sum::<f32>().max(f32::EPSILON).ln()
            })
            .collect()
    }
}

/// Trojúhelníková pásma, která se směrem k výškám rozšiřují stejně jako sluch.
fn bands() -> Vec<Vec<(usize, f32)>> {
    let mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
    let (low, high) = (mel(20.0), mel(RATE as f32 / 2.0));
    let width = (high - low) / (BANDS + 1) as f32;
    (0..BANDS)
        .map(|b| {
            let left = low + b as f32 * width;
            (0..SPECTRUM / 2)
                .filter_map(|i| {
                    let at = (mel(i as f32 * RATE as f32 / SPECTRUM as f32) - left) / width;
                    let weight = at.min(2.0 - at);
                    (weight > 0.0).then_some((i, weight))
                })
                .collect()
        })
        .collect()
}

/// Rychlá Fourierova transformace na místě, délka je mocnina dvou.
fn fourier(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        for k in 0..len / 2 {
            let (s, c) = (-2.0 * PI * k as f32 / len as f32).sin_cos();
            for a in (k..n).step_by(len) {
                let b = a + len / 2;
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        len *= 2;
    }
}

/// Převede zvuk na frekvenci modelu. Co je nad ní, odfiltruje, ať to nezkreslí zbytek.
fn resample(sound: &[f32], rate: usize) -> Vec<f32> {
    if rate == RATE {
        return sound.to_vec();
    }
    let ratio = rate as f64 / RATE as f64;
    let cut = 0.95 / ratio.max(1.0);
    let reach = 16.0 * ratio.max(1.0);
    // Poměr se opakuje, stačí tedy spočítat filtr pro každou polohu jednou.
    let (mut a, mut b) = (rate, RATE);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let phases = RATE / a;
    let taps: Vec<Vec<f32>> = (0..phases)
        .map(|p| {
            let at = p as f64 * ratio;
            let first = (at - reach).ceil() as i64;
            (0..=(2.0 * reach) as i64)
                .map(|k| {
                    let x = (first + k) as f64 - at;
                    let t = std::f64::consts::PI * x * cut;
                    let sinc = if t.abs() < 1e-9 { 1.0 } else { t.sin() / t };
                    let hann =
                        0.5 + 0.5 * (std::f64::consts::PI * (x / reach).clamp(-1.0, 1.0)).cos();
                    (cut * sinc * hann) as f32
                })
                .collect()
        })
        .collect();
    (0..(sound.len() as f64 / ratio) as usize)
        .map(|i| {
            let (turn, phase) = (i / phases, i % phases);
            let base = (turn * (rate / a)) as i64;
            let first = base + (phase as f64 * ratio - reach).ceil() as i64;
            taps[phase]
                .iter()
                .enumerate()
                .filter_map(|(k, w)| {
                    let at = usize::try_from(first + k as i64).ok()?;
                    Some(sound.get(at)? * w)
                })
                .sum()
        })
        .collect()
}

fn unit(mut v: Vec<f32>) -> Vec<f32> {
    let size = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.iter_mut().for_each(|x| *x /= size);
    v
}

/// Podobnost dvou otisků, 1 je stejný hlas a kolem 0 úplně jiný.
pub fn likeness(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Společný otisk více vět.
pub fn common<'a>(prints: impl IntoIterator<Item = &'a [f32]>) -> Vec<f32> {
    let mut sum: Vec<f32> = Vec::new();
    for print in prints {
        sum.resize(print.len(), 0.0);
        sum.iter_mut().zip(print).for_each(|(s, p)| *s += p);
    }
    unit(sum)
}

/// Kde model leží. Když v nastavení není, zkusí ho najít vedle místního modelu.
pub fn model_file(set: &str, near: &str) -> PathBuf {
    const FILE: &str = "hlas-uzivatele/wespeaker_en_voxceleb_resnet34_LM.onnx";
    if !set.is_empty() {
        return set.into();
    }
    Path::new(near)
        .ancestors()
        .skip(1)
        .map(|dir| dir.join(FILE))
        .find(|f| f.is_file())
        .unwrap_or_else(|| FILE.into())
}

/// Zvuk z nahrávky WAV a jeho frekvence.
#[cfg(test)]
pub fn recording(file: &Path) -> (Vec<f32>, u32) {
    let data = std::fs::read(file).unwrap();
    let rate = u32::from_le_bytes(data[24..28].try_into().unwrap());
    let samples = data[44..].as_chunks::<2>().0.iter();
    let sound = samples.map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0);
    (sound.collect(), rate)
}

/// Věta dlouhá `seconds`, jejíž hlas se zkušebnímu uživateli podobá z `alike`.
#[cfg(test)]
pub fn sample(alike: f32, seconds: f32) -> (Owner, Print) {
    let owner = Owner {
        otisk: vec![1.0, 0.0],
        obvykle: 0.85,
    };
    let voice = vec![alike, (1.0 - alike * alike).sqrt()];
    (owner, Print { voice, seconds })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f32, rate: usize) -> Vec<f32> {
        (0..rate)
            .map(|i| (2.0 * PI * f * i as f32 / rate as f32).sin() * 0.3)
            .collect()
    }

    /// Čte se na vlákně poslechu, které žádnou řeč nemá. Řeč se pozná až v okně.
    #[test]
    fn reading_trouble_speaks_the_language_of_the_window() {
        use crate::reply::{Lang, within};

        let now = Instant::now();
        let mut reading = Reading::new(now);
        let shown = |r: &Reading, lang| {
            within(lang, || r.trouble.as_ref().map(ToString::to_string)).unwrap_or_default()
        };
        assert!(!reading.hear(Err(anyhow::anyhow!("x")), now));
        assert!(shown(&reading, Lang::En).starts_with("Your sentence is fine"));
        assert!(reading.hear(Ok(None), now));
        let (cs, en) = (shown(&reading, Lang::Cs), shown(&reading, Lang::En));
        assert!(cs.starts_with("Zatím jsem slyšela jen 0,0 s"), "{cs}");
        assert!(en.starts_with("So far I have heard only 0.0 s"), "{en}");

        // Důvod, proč nejde model načíst, má v obou větách svou řeč.
        let missing = Model::load(Path::new("Q:/neni.onnx"), Path::new("Q:/"))
            .err()
            .unwrap();
        reading.hear(Err(missing), now);
        let (cs, en) = (shown(&reading, Lang::Cs), shown(&reading, Lang::En));
        assert!(cs.ends_with("chybí Q:/neni.onnx"), "{cs}");
        assert!(en.ends_with("Q:/neni.onnx is missing"), "{en}");
    }

    #[test]
    fn resampling_keeps_speech_and_drops_the_rest() {
        let level = |s: &[f32]| {
            let s = &s[2000..14_000];
            (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
        };
        for rate in [16_000, 44_100, 48_000] {
            let kept = resample(&tone(1000.0, rate), rate);
            assert!(kept.len().abs_diff(RATE) <= 1);
            assert!(
                (level(&kept) - 0.212).abs() < 0.005,
                "{rate}: {}",
                level(&kept)
            );
            let same = tone(1000.0, RATE);
            let off = kept[2000..14_000]
                .iter()
                .zip(&same[2000..])
                .map(|(a, b)| (a - b).abs());
            assert!(off.fold(0.0, f32::max) < 0.01);
        }
        assert!(level(&resample(&tone(12_000.0, 48_000), 48_000)) < 0.002);
    }

    #[test]
    fn fourier_finds_the_tone() {
        let mut re: Vec<f32> = (0..512)
            .map(|i| (2.0 * PI * 32.0 * i as f32 / 512.0).cos())
            .collect();
        let mut im = vec![0.0; 512];
        fourier(&mut re, &mut im);
        assert!((re[32] - 256.0).abs() < 0.01 && re[31].abs() < 0.01 && im[32].abs() < 0.01);
    }

    fn print(alike: f32, seconds: f32) -> Print {
        sample(alike, seconds).1
    }

    #[test]
    fn short_sentences_stay_unsure() {
        let owner = sample(1.0, 1.0).0;
        for (alike, seconds, whose) in [
            (0.8, 3.0, Whose::Owner),
            (0.57, 3.0, Whose::Unsure),
            (0.4, 3.0, Whose::Other),
            (0.6, 1.3, Whose::Owner),
            (0.3, 1.3, Whose::Other),
            (0.3, 0.8, Whose::Unsure),
            (0.05, 0.8, Whose::Other),
            // Ze samotného „ano“ se nepozná nic.
            (0.05, 0.4, Whose::Unsure),
            (0.9, 0.4, Whose::Unsure),
        ] {
            assert_eq!(
                owner.judge(&print(alike, seconds)).0,
                whose,
                "{alike} {seconds}"
            );
        }
    }

    #[test]
    fn reading_needs_whole_sentences_of_one_voice() {
        let now = Instant::now();
        let mut reading = Reading::new(now);
        reading.hear(Err(anyhow!("model nejde spustit")), now);
        let why = reading.trouble.as_ref().unwrap().now();
        assert!(reading.at() == 0 && why.contains("model nejde spustit"));
        reading.hear(Ok(None), now);
        reading.hear(Ok(Some(print(1.0, 1.0))), now);
        assert!(reading.at() == 0 && reading.trouble.is_some());
        reading.hear(Ok(Some(print(1.0, 3.0))), now);
        reading.hear(Ok(Some(print(0.1, 3.0))), now);
        assert!(reading.at() == 1 && reading.trouble.is_some());
        while reading.wanted().is_some() {
            assert!(reading.owner().is_none());
            reading.hear(Ok(Some(print(0.98, 3.0))), now);
        }
        assert!(reading.trouble.is_none());
        let owner = reading.owner().unwrap();
        assert!((0.85..=0.9).contains(&owner.obvykle));
        assert_eq!(owner.judge(&print(0.97, 3.0)).0, Whose::Owner);
        assert!(!reading.is_abandoned(now) && reading.is_abandoned(now + LIMIT * 2));
    }

    /// `LUNA_HLASY`: složka s nahrávkami `hlas_z_1.wav` (zápis) a `hlas_3_1.wav` (zkouška).
    #[test]
    #[ignore = "potřebuje model a nahrávky"]
    fn voices_differ() {
        let dir = PathBuf::from(std::env::var("LUNA_HLASY").unwrap());
        let mut model = Model::load(
            Path::new("F:/Luna/hlas-uzivatele/wespeaker_en_voxceleb_resnet34_LM.onnx"),
            Path::new("F:/Luna/hlasy/supertonic-3"),
        )
        .unwrap();
        let mut all = Vec::new();
        let (mut spent, mut heard) = (0.0, 0.0);
        for file in std::fs::read_dir(dir).unwrap().flatten() {
            let name = file
                .path()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let (sound, rate) = recording(&file.path());
            let start = std::time::Instant::now();
            if let Some(p) = model.print(&sound, rate).unwrap() {
                spent += start.elapsed().as_secs_f32();
                heard += p.seconds;
                let parts: Vec<String> = name.split('_').map(Into::into).collect();
                all.push((parts[0].clone(), parts[1].clone(), parts[2].clone(), p));
            }
        }
        println!(
            "{} nahrávek, {:.0} ms na sekundu řeči",
            all.len(),
            spent / heard * 1000.0
        );
        // Kolikrát by se Luna spletla.
        let mut names: Vec<&String> = all.iter().map(|a| &a.0).collect();
        names.sort();
        names.dedup();
        let mut table = std::collections::BTreeMap::<_, [usize; 3]>::new();
        for name in names {
            let read = all.iter().filter(|a| a.0 == *name && a.1 == "z");
            let owner = Owner::of(&read.map(|a| a.3.clone()).collect::<Vec<_>>());
            for (who, kind, _, p) in all.iter().filter(|a| a.1 != "z") {
                let row = table.entry((who == name, kind.clone())).or_default();
                row[owner.judge(p).0 as usize] += 1;
            }
        }
        for ((own, kind), [other, unsure, owner]) in table {
            let who = if own { "uživatel" } else { "cizí" };
            println!("{who}, asi {kind} s: cizí {other}, nejistá {unsure}, uživatel {owner}");
        }
        for (who, kind, n, p) in &all {
            let mut owners: Vec<&String> = all.iter().map(|a| &a.0).collect();
            owners.sort();
            owners.dedup();
            for owner in owners {
                let mine = all.iter().filter(|a| a.0 == *owner && a.1 == "z");
                // Zápis se neporovnává sám se sebou.
                let mine = mine.filter(|a| !(kind == "z" && a.0 == *who && a.2 == *n));
                let center = common(mine.map(|a| a.3.voice.as_slice()));
                println!(
                    "SKORE\t{owner}\t{who}\t{kind}\t{n}\t{:.2}\t{:.3}",
                    p.seconds,
                    likeness(&center, &p.voice)
                );
            }
        }
    }
}
