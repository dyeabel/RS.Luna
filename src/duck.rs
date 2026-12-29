//! Ztišení hudby, když mluví uživatel nebo Luna.
//!
//! Každé aplikaci, která zrovna hraje, se na chvíli sníží hlasitost v mixéru Windows a pak
//! vrátí. Windows si hlasitost aplikace pamatují, proto si Luna dluh poznamená do souboru
//! a po pádu ji vrátí při dalším spuštění. V souboru jsou jen čísla, žádná jména.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "ztiseno.json";
/// Na kolik původní hlasitosti se ztiší.
const QUIET: f32 = 0.25;
/// Tak dlouho po posledním slově se ještě čeká, jestli nepřijde další.
const PAUSE: Duration = Duration::from_millis(1500);
const STEP: Duration = Duration::from_millis(30);
const DOWN: u8 = 5;
const UP: u8 = 12;
/// Tolik se liší hlasitost, kterou mezitím změnil někdo jiný.
const TOUCHED: f32 = 0.02;
/// Hovor se neztišuje, uživatel by neslyšel, s kým mluví.
const CALLS: &[&str] = &[
    "teams",
    "zoom",
    "discord",
    "skype",
    "webex",
    "slack",
    "whatsapp",
    "signal",
    "telegram",
    "teamspeak",
    "ts3client",
    "mumble",
    "phoneexperiencehost",
];

/// Jedna aplikace v mixéru. Aplikace i její právě běžící zvuk mají číslo místo jména.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sound {
    pub id: u64,
    pub app: u64,
    pub level: f32,
    pub plays: bool,
}

pub trait Mixer {
    fn sounds(&mut self) -> Vec<Sound>;
    fn set(&mut self, id: u64, level: f32);
}

/// Ztišená aplikace, které se dluží původní hlasitost.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Debt {
    #[serde(skip)]
    id: u64,
    app: u64,
    was: f32,
    now: f32,
}

struct Ducker<M> {
    mixer: M,
    debts: Vec<Debt>,
    file: PathBuf,
    quiet: bool,
    step: Duration,
}

impl<M: Mixer> Ducker<M> {
    fn new(mixer: M, file: PathBuf, step: Duration) -> Self {
        let saved = fs::read(&file).ok();
        let debts = saved.and_then(|s| serde_json::from_slice(&s).ok());
        Self {
            mixer,
            debts: debts.unwrap_or_default(),
            file,
            quiet: false,
            step,
        }
    }

    fn save(&self) {
        let done = if self.debts.is_empty() {
            fs::remove_file(&self.file).or_else(|e| match e.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(e),
            })
        } else {
            let json = serde_json::to_vec(&self.debts).unwrap_or_default();
            fs::write(&self.file, json)
        };
        if let Err(e) = done {
            crate::problem!("ztišení hudby: {e}"; "lowering the music: {e}");
        }
    }

    fn down(&mut self) {
        if self.quiet {
            return;
        }
        self.up(1);
        self.quiet = true;
        let older: Vec<u64> = self.debts.iter().map(|d| d.app).collect();
        for sound in self.mixer.sounds() {
            let owed = older.contains(&sound.app);
            if sound.plays && sound.level > 0.0 && !owed {
                self.debts.push(Debt {
                    id: sound.id,
                    app: sound.app,
                    was: sound.level,
                    now: sound.level * QUIET,
                });
            }
        }
        if self.debts.is_empty() {
            return;
        }
        // Zapsat napřed, ať po pádu uprostřed ztišování není co hádat.
        self.save();
        let debts = self.debts.clone();
        self.fade(DOWN, debts.iter().map(|d| (d.id, d.was, d.now)));
    }

    /// Vrátí hlasitost všem, kdo ještě hrají. Ostatní počkají, až se zase ozvou.
    fn up(&mut self, steps: u8) {
        self.quiet = false;
        if self.debts.is_empty() {
            return;
        }
        let sounds = self.mixer.sounds();
        let mut back: Vec<(u64, f32, f32)> = Vec::new();
        self.debts.retain(|debt| {
            let same = sounds.iter().find(|s| s.id == debt.id);
            // Prohlížeč může hrát z více míst naráz, každé dostane zpátky svoje.
            let mut free = sounds.iter().filter(|s| !back.iter().any(|b| b.0 == s.id));
            let Some(sound) = same.or_else(|| free.find(|s| s.app == debt.app)) else {
                return true;
            };
            // Kdo si mezitím hlasitost změnil sám, tomu se nechá.
            if (sound.level - debt.now).abs() <= TOUCHED {
                back.push((sound.id, sound.level, debt.was));
            }
            false
        });
        self.fade(steps, back.into_iter());
        self.save();
    }

    fn fade(&mut self, steps: u8, sounds: impl Iterator<Item = (u64, f32, f32)> + Clone) {
        for i in 1..=steps {
            let part = f32::from(i) / f32::from(steps);
            for (id, from, to) in sounds.clone() {
                self.mixer.set(id, from + (to - from) * part);
            }
            if i < steps {
                thread::sleep(self.step);
            }
        }
    }
}

/// Kdy má být ticho. Mezi větami a při přemýšlení hudba nenaskakuje.
#[derive(Default)]
pub struct Hush(Option<Instant>);

impl Hush {
    /// `heard`: někdo mluví, `thinks`: na odpověď se čeká. Vrátí změnu.
    pub fn update(&mut self, heard: bool, thinks: bool, now: Instant) -> Option<bool> {
        let was = self.0;
        if heard || thinks && was.is_some() {
            self.0 = Some(now);
            return was.is_none().then_some(true);
        }
        self.0
            .take_if(|last| now.saturating_duration_since(*last) > PAUSE)
            .map(|_| false)
    }
}

enum Order {
    Quiet(bool),
    /// Vrátit hned a dát vědět.
    Lift(mpsc::Sender<()>),
}

static ORDERS: Mutex<Option<mpsc::Sender<Order>>> = Mutex::new(None);

fn send(order: Order) -> bool {
    let orders = ORDERS.lock().unwrap();
    orders.as_ref().is_some_and(|o| o.send(order).is_ok())
}

pub fn quiet(on: bool) {
    send(Order::Quiet(on));
}

/// Vrátí hlasitost hned. Volá se, než s ní bude hýbat někdo jiný a než Luna skončí.
pub fn lift() {
    let (done, wait) = mpsc::channel();
    if send(Order::Lift(done)) {
        let _ = wait.recv_timeout(Duration::from_secs(2));
    }
}

/// Spustí ztišování a vrátí, co zůstalo ztišené po pádu.
#[cfg(windows)]
pub fn start(data: &Path) {
    let (orders, work) = mpsc::channel();
    *ORDERS.lock().unwrap() = Some(orders);
    let file = data.join(FILE);
    // bez odpovědi: jen tlumí zvuk
    thread::spawn(move || {
        let mut ducker = Ducker::new(os::Windows::default(), file, STEP);
        ducker.up(1);
        loop {
            // Zavřená aplikace svůj dluh dostane, až se zase ozve.
            match work.recv_timeout(Duration::from_secs(10)) {
                Ok(Order::Quiet(true)) => ducker.down(),
                Ok(Order::Quiet(false)) => ducker.up(UP),
                Ok(Order::Lift(done)) => {
                    ducker.up(1);
                    let _ = done.send(());
                }
                Err(mpsc::RecvTimeoutError::Timeout) if !ducker.quiet => ducker.up(1),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

#[cfg(windows)]
mod os {
    use std::hash::{DefaultHasher, Hash, Hasher};

    use windows::{
        Win32::{
            Foundation::S_OK,
            Media::Audio::{
                AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
                IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
            },
            System::Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            },
        },
        core::{Interface, PWSTR, Result},
    };

    use super::{CALLS, Mixer, Sound};

    #[derive(Default)]
    pub struct Windows(Vec<(u64, ISimpleAudioVolume)>);

    fn taken(text: PWSTR) -> String {
        // SAFETY: text přidělily Windows, je ukončený nulou a uvolní se právě jednou.
        unsafe {
            let copy = text.to_string().unwrap_or_default();
            CoTaskMemFree(Some(text.0.cast()));
            copy
        }
    }

    fn number(text: &str) -> u64 {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    }

    impl Windows {
        fn look(&mut self) -> Result<Vec<Sound>> {
            let mut sounds = Vec::new();
            self.0.clear();
            // SAFETY: běžná COM volání, ukazatele spravuje knihovna windows.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let manager: IAudioSessionManager2 = devices
                    .GetDefaultAudioEndpoint(eRender, eConsole)?
                    .Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
                for i in 0..sessions.GetCount()? {
                    let session = sessions.GetSession(i)?;
                    let control: IAudioSessionControl2 = session.cast()?;
                    let own = control.GetProcessId().unwrap_or(0) == std::process::id();
                    if own || control.IsSystemSoundsSession() == S_OK {
                        continue;
                    }
                    let app = taken(control.GetSessionIdentifier()?);
                    let lower = app.to_lowercase();
                    let program = lower.rsplit('\\').next().unwrap_or_default();
                    if CALLS.iter().any(|c| program.contains(c)) {
                        continue;
                    }
                    let volume: ISimpleAudioVolume = session.cast()?;
                    let id = number(&taken(control.GetSessionInstanceIdentifier()?));
                    sounds.push(Sound {
                        id,
                        app: number(&app),
                        level: volume.GetMasterVolume()?,
                        plays: session.GetState()? == AudioSessionStateActive
                            && !volume.GetMute()?.as_bool(),
                    });
                    self.0.push((id, volume));
                }
            }
            Ok(sounds)
        }
    }

    impl Mixer for Windows {
        fn sounds(&mut self) -> Vec<Sound> {
            // Bez reproduktorů není co ztišovat.
            self.look().unwrap_or_default()
        }

        fn set(&mut self, id: u64, level: f32) {
            for (_, volume) in self.0.iter().filter(|(known, _)| *known == id) {
                // SAFETY: rozhraní patří tomuto vláknu.
                let _ = unsafe { volume.SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null()) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake(Vec<Sound>);

    impl Mixer for Fake {
        fn sounds(&mut self) -> Vec<Sound> {
            self.0.clone()
        }
        fn set(&mut self, id: u64, level: f32) {
            for sound in self.0.iter_mut().filter(|s| s.id == id) {
                sound.level = level;
            }
        }
    }

    fn sound(id: u64, level: f32, plays: bool) -> Sound {
        Sound {
            id,
            app: id * 10,
            level,
            plays,
        }
    }

    fn ducker(name: &str, sounds: &[Sound]) -> Ducker<Fake> {
        let file = std::env::temp_dir().join(format!("luna-{name}-{}", std::process::id()));
        let _ = fs::remove_file(&file);
        Ducker::new(Fake(sounds.to_vec()), file, Duration::ZERO)
    }

    /// V procentech.
    fn levels(d: &Ducker<Fake>) -> Vec<i32> {
        let percent = |s: &Sound| (s.level * 100.0).round() as i32;
        d.mixer.0.iter().map(percent).collect()
    }

    #[test]
    fn music_gets_quiet_and_comes_back() {
        let mut d = ducker(
            "ztis",
            &[
                sound(1, 0.8, true),
                sound(2, 0.5, false),
                sound(3, 0.4, true),
            ],
        );
        d.down();
        d.down();
        assert_eq!(levels(&d), [20, 50, 10]);
        assert!(d.file.exists());
        // Třetí si uživatel mezitím zesílil.
        d.mixer.set(3, 0.9);
        d.up(UP);
        assert_eq!(levels(&d), [80, 50, 90]);
        assert!(!d.file.exists());
    }

    #[test]
    fn volume_is_returned_even_after_a_crash_or_a_closed_app() {
        let mut d = ducker("ztis-pad", &[sound(1, 0.8, true)]);
        d.down();
        // Po pádu začíná nová Luna jen se souborem a zvuk má nové číslo.
        let left = Sound {
            id: 7,
            ..d.mixer.0[0]
        };
        let mut next = Ducker::new(Fake(Vec::new()), d.file.clone(), Duration::ZERO);
        next.up(1);
        assert!(next.file.exists(), "aplikace nehraje, dluh trvá");
        next.mixer.0.push(left);
        next.up(1);
        assert_eq!(levels(&next), [80]);
        assert!(!next.file.exists());
    }

    #[test]
    fn music_waits_until_the_talk_is_over() {
        let (mut hush, start) = (Hush::default(), Instant::now());
        let mut at =
            |ms: u64, heard, thinks| hush.update(heard, thinks, start + Duration::from_millis(ms));
        // Samotná práce na pozadí hudbu neztiší.
        assert_eq!(at(0, false, true), None);
        assert_eq!(at(100, true, false), Some(true));
        assert_eq!(at(5000, false, true), None);
        assert_eq!(at(6000, true, false), None);
        assert_eq!(at(7000, false, false), None);
        assert_eq!(at(7600, false, false), Some(false));
        assert_eq!(at(9000, false, false), None);
    }

    /// Skutečný mixér, ale jen zvuk, který si pustila zkouška.
    #[cfg(windows)]
    struct Ours(os::Windows, Vec<u64>);

    #[cfg(windows)]
    impl Mixer for Ours {
        fn sounds(&mut self) -> Vec<Sound> {
            let mut all = self.0.sounds();
            all.retain(|s| !self.1.contains(&s.id));
            all
        }
        fn set(&mut self, id: u64, level: f32) {
            self.0.set(id, level);
        }
    }

    /// Pustí v jiném programu ticho a ztiší ho. Hlasitosti ostatních programů se nedotkne.
    #[cfg(windows)]
    #[test]
    #[ignore = "potřebuje reproduktory"]
    fn real_program_gets_quiet() {
        let silence = std::env::temp_dir().join("luna-ticho.wav");
        let (rate, seconds) = (8000u32, 8u32);
        let size = rate * seconds * 2;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(size.to_le_bytes());
        wav.resize(wav.len() + size as usize, 0);
        fs::write(&silence, wav).unwrap();

        let mut mixer = os::Windows::default();
        let known = mixer.sounds().iter().map(|s| s.id).collect();
        let play = format!(
            "(New-Object Media.SoundPlayer '{}').PlaySync()",
            silence.display()
        );
        let mut player = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &play])
            .spawn()
            .unwrap();
        let file = std::env::temp_dir().join("luna-ztis-zkouska");
        let mut d = Ducker::new(Ours(mixer, known), file, STEP);
        let waiting = Instant::now();
        while !d.mixer.sounds().iter().any(|s| s.plays) {
            assert!(waiting.elapsed().as_secs() < 8, "nic nehraje");
            thread::sleep(Duration::from_millis(100));
        }
        let level = |d: &mut Ducker<Ours>| d.mixer.sounds()[0].level;
        let before = level(&mut d);
        d.down();
        let quiet = level(&mut d);
        d.up(UP);
        let after = level(&mut d);
        player.wait().unwrap();
        println!("{before} → {quiet} → {after}");
        assert!((quiet - before * QUIET).abs() < 0.01 && (after - before).abs() < 0.01);
    }
}
