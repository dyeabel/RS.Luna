//! Dlouhá práce stranou. Kreslení, překlad nebo hledání v dokumentech další věta ani „pšt“
//! nezahodí: běží dál a výsledek zazní, až bude klid. Zastaví ji jen výslovné přání.
//!
//! Klikání a psaní v oknech sem nepatří, tam musí slovo uživatele zabrat hned. Claude tu je,
//! jen když přemýšlí déle a ještě nic neudělal ani neřekl: na čerstvou otázku se totiž
//! navazuje, když uživatel ještě nedomluvil.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::drawing::Progress;

/// Jak dlouho po odložení obrázku je další věta o obrázku jeho oprava.
const RECENT: Duration = Duration::from_secs(40);
/// Jak dlouho Claude přemýšlí, než je z toho práce, kterou další věta nezahodí.
const LONG_THOUGHT: Duration = Duration::from_secs(8);

fn plural_of(count: u64, cs: [&'static str; 3], en: [&'static str; 2]) -> &'static str {
    match crate::reply::current() {
        crate::reply::Lang::Cs => plural(count, cs[0], cs[1], cs[2]),
        crate::reply::Lang::En => en[usize::from(count != 1)],
    }
}

pub(super) fn plural(
    count: u64,
    one: &'static str,
    few: &'static str,
    many: &'static str,
) -> &'static str {
    match count {
        1 => one,
        2..=4 => few,
        _ => many,
    }
}

/// Druh dlouhé práce.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Chore {
    Drawing,
    Documents,
    Text,
    Mail,
    Code,
    Week,
    Claude,
    /// Čeká se, až telefon potvrdí budík nebo časovač.
    Phone,
    /// Úkol na víc kroků.
    Plan,
    /// Claude čeká, až uživatel vyplní formulář.
    Form,
}

impl Chore {
    /// „Já právě kreslím obrázek.“
    fn doing(self) -> &'static str {
        use crate::reply::Text;
        match self {
            Self::Drawing => Text("kreslím obrázek", "drawing a picture"),
            Self::Documents => Text("hledám v dokumentech", "searching the documents"),
            Self::Text => Text("pracuji s textem", "working with a text"),
            Self::Mail => Text("dívám se do pošty", "looking into your mail"),
            Self::Code => Text("řeším programování", "working on programming"),
            Self::Week => Text("chystám týdenní souhrn", "preparing the weekly summary"),
            Self::Claude => Text("přemýšlím s Claudem", "thinking with Claude"),
            Self::Phone => Text("čekám na telefon", "waiting for the phone"),
            Self::Plan => Text("dělám na úkolu", "working on a task"),
            Self::Form => Text("čekám na formulář", "waiting for a form"),
        }
        .now()
    }

    /// Začátky slov, kterými se o práci mluví.
    fn words(self) -> &'static [&'static str] {
        match self {
            Self::Drawing => &[
                "obraz", "kresl", "nekresl", "generov", "generuj", "negener", "malov",
            ],
            Self::Documents => &["hledan", "hledat", "nehled", "dokument"],
            Self::Text => &[
                "preklad", "neprekl", "cteni", "cist", "necti", "prilo", "soubor",
            ],
            Self::Mail => &["post", "mail"],
            Self::Code => &["program", "kod", "claud"],
            Self::Week => &["souhrn", "tidenni"],
            Self::Claude => &["claud", "otazk", "nepremisl", "premisl"],
            Self::Phone => &[],
            Self::Plan => &["ukol"],
            Self::Form => &["formular"],
        }
    }
}

/// Dlouhá práce, na kterou se jde zeptat a která jde zastavit.
pub(super) struct Work {
    pub id: u64,
    pub chore: Chore,
    pub label: String,
    pub progress: Progress,
    pub since: Instant,
}

impl Work {
    pub fn is_drawing(&self) -> bool {
        self.chore == Chore::Drawing
    }

    pub fn new(chore: Chore, label: &str) -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self {
            id: LAST.fetch_add(1, Ordering::Relaxed) + 1,
            chore,
            label: label.into(),
            progress: Progress::default(),
            since: Instant::now(),
        }
    }

    /// „Kreslím obrázek: hroch. Krok 3 z 8, trvá to 20 vteřin.“
    fn told(&self) -> String {
        let long = match self.since.elapsed().as_secs() {
            0..3 => String::new(),
            s @ 3..90 => say!(
                "trvá to {s} {}",
                "it has taken {s} {}",
                plural_of(
                    s,
                    ["vteřinu", "vteřiny", "vteřin"], // jen česky: tvary k české větě
                    ["second", "seconds"],
                )
            ),
            s => {
                let m = (s + 30) / 60;
                say!(
                    "trvá to {m} {}",
                    "it has taken {m} {}",
                    plural_of(
                        m,
                        ["minutu", "minuty", "minut"], // jen česky: tvary k české větě
                        ["minute", "minutes"],
                    )
                )
            }
        };
        let mut rest = [self.progress.get(), long];
        let mut parts = rest.iter_mut().filter(|p| !p.is_empty());
        if let Some(first) = parts.next() {
            let start: String = first.chars().take(1).flat_map(char::to_uppercase).collect();
            *first = start + &first.chars().skip(1).collect::<String>();
        }
        let rest: Vec<String> = rest.into_iter().filter(|p| !p.is_empty()).collect();
        match rest.is_empty() {
            true => format!("{}.", self.label),
            false => format!("{}. {}.", self.label, rest.join(", ")),
        }
    }
}

/// Práce, která běží vedle rozhovoru, i s tím, co k ní rozhovor věděl.
pub(super) struct Aside {
    work: Work,
    turn: JoinHandle<Result<()>>,
    answers: mpsc::UnboundedReceiver<Event>,
    asked: String,
    said: String,
    by_claude: bool,
    by_claude_code: bool,
    pub(super) phone: Option<Line>,
    /// Řeč povelu, kterým práce začala.
    lang: crate::reply::Lang,
    /// Obrázek už práce ukázala, konečná odpověď ho teprve ohlásí.
    pictured: bool,
}

impl Aside {
    /// Má už co říct?
    fn is_ready(&self) -> bool {
        !self.answers.is_empty() || self.turn.is_finished()
    }

    /// Co o práci zatím stojí v rozhovoru.
    fn note(&self) -> String {
        // Poznámka se hledá v historii, proto je vždy v řeči své práce.
        crate::reply::within(self.lang, || {
            say!(
                "{} (ještě na tom pracuji)",
                "{} (I am still working on it)",
                self.work.label
            )
        })
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        self.turn.abort();
    }
}

/// Chce uživatel zastavit práci? `about`: řeč je o ní, takže stačí „zruš to“. Samotné „dost“
/// nebo „pšt“ Lunu jen ztiší.
pub(super) fn is_stop(text: &str, chore: Chore, about: bool) -> bool {
    let english = english_stop(text);
    let text = english.unwrap_or(text);
    crate::mixed::either(text, |said| stops(said, chore, about).then_some(())).is_some()
}

/// Celé anglické věty, které práci zastaví. „Don't stop searching“ mezi nimi není a „stop it“
/// se jinde čte jako pauza hudby.
// jen česky: povel pro pravidla níž
fn english_stop(text: &str) -> Option<&'static str> {
    let mut words = crate::english::plain(&text.split_whitespace().collect::<Vec<_>>());
    words.retain(|w| !["please", "luna", "luno"].contains(&w.as_str()));
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (verb, rest) = words.split_first()?;
    if !["stop", "cancel"].contains(verb) {
        return None;
    }
    let what = match rest {
        ["the" | "that" | "this" | "my", what] => what,
        [what] => what,
        _ => return None,
    };
    Some(match *what {
        "searching" | "search" => "zruš hledání",
        "translating" | "translation" => "zruš překlad",
        "it" | "that" | "this" => "zruš to",
        "everything" | "all" => "zruš všechno",
        _ => return None,
    })
}

fn stops(text: &str, chore: Chore, about: bool) -> bool {
    let words = normalize(text);
    let starts = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    let is = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let refuses = [
        "nekresl", "negener", "nehled", "neprekl", "necti", "nemaluj",
    ];
    let ends = starts(&["zrus", "zastav", "prestan", "ukonc", "prerus"])
        || is(&["nech", "nechte", "stopni"])
        || starts(&refuses);
    // Přání už telefon má, zastavit by šlo jen čekání.
    if chore == Chore::Phone {
        return false;
    }
    let named = starts(chore.words());
    let it = about && words.len() <= 4 && is(&["to", "ho", "tohle", "toho", "vsechno"]);
    ends && (named || it)
}

/// Ptá se uživatel, co Luna dělá? `Some(true)`: jistě, i když nic neběží. `Some(false)`:
/// jen když nějaká práce běží, jinak věta mluví o něčem jiném.
pub(super) fn asks_about_work(text: &str) -> Option<bool> {
    crate::mixed::either(text, asks)
}

fn asks(text: &str) -> Option<bool> {
    let words = normalize(text);
    let words: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| {
            ![
                "luno", "luna", "prosim", "te", "a", "tak", "mi", "rekni", "hele",
            ]
            .contains(w)
        })
        .collect();
    let said = words.join(" ");
    let starts = |any: &[&str]| any.iter().any(|s| said.starts_with(s));
    let short = words.len() <= 7;
    let sure = short
        && (starts(&[
            "na cem pracujes",
            "na cem ted pracujes",
            "na cem prave",
            "na cem delas",
            "na cem ted delas",
        ]) || starts(&[
            "co delas",
            "co ted delas",
            "co prave delas",
            "co zrovna delas",
        ]) && words.len() <= 4);
    if sure {
        return Some(true);
    }
    let maybe = starts(&[
        "jak jsi daleko",
        "jak daleko",
        "jak je to daleko",
        "jak dlouho jeste",
        "jak dlouho to jeste",
        "jak dlouho to bude",
        "jak dlouho budes",
        "za jak dlouho to",
        "kdy to bude",
        "kdy to budes",
        "uz to mas",
        "uz to bude",
        "uz je to hotov",
        "uz jsi hotov",
        "mas uz to",
        "mas to uz",
        "jak to jde",
        "jak to pokracuje",
        "jak to vipada s",
        "jak je na tom",
        "co obrazek",
        "co ten obrazek",
        "kde je ten obrazek",
        "delas na tom",
        "pracujes na tom",
        "jeste na tom",
        "porad na tom",
    ]);
    (short && maybe).then_some(false)
}

impl Assistant {
    /// Vezme si Clauda pro sebe. Odložené otázky na něj zahodí, jinak by se čekalo, až
    /// odpoví, a Luna by do té doby neslyšela.
    pub(super) async fn claim_brain(&mut self) -> Option<OwnedMutexGuard<Brain>> {
        let brain = Arc::clone(self.brain.as_ref()?);
        self.asides
            .retain(|a| !a.by_claude && a.work.chore != Chore::Claude);
        let free = Arc::clone(&brain).lock_owned();
        if let Ok(free) = tokio::time::timeout(Duration::from_millis(200), free).await {
            return Some(free);
        }
        // Čtení nebo pošta si ke Claudovi došly až stranou. Kreslení ho nepotřebuje nikdy.
        self.asides.retain(|a| a.work.chore == Chore::Drawing);
        Some(brain.lock_owned().await)
    }

    /// Zahodí odloženou práci, která čeká na formulář.
    pub(super) fn drop_form_aside(&mut self) -> bool {
        let waits = |a: &Aside| a.work.chore == Chore::Form;
        let Some(at) = self.asides.iter().position(waits) else {
            return false;
        };
        let note = self.asides.remove(at).note();
        self.history.retain(|e| e.answer != note);
        true
    }

    /// Formulář už nikdo nevyplňuje, práce zase jen přemýšlí.
    pub(super) fn form_answered(&mut self) {
        self.chore.take_if(|w| w.chore == Chore::Form);
        for aside in &mut self.asides {
            if aside.work.chore == Chore::Form {
                let waiting = aside.note();
                aside.work = crate::reply::within(aside.lang, || {
                    Work::new(Chore::Claude, &say!("Ptám se Clauda", "Asking Claude"))
                });
                // Záznam zůstane: bez něj by první otázka vypadala, že rozhovor ještě není,
                // a přesun do telefonu by odloženou práci zahodil.
                let note = aside.note();
                for said in self.history.iter_mut().filter(|e| e.answer == waiting) {
                    said.answer.clone_from(&note);
                }
            }
        }
    }

    /// Uvolní místo další větě. Dlouhá práce pokračuje stranou, ostatní končí.
    pub(super) async fn make_way(&mut self) {
        let chore = self.chore.take().or_else(|| self.long_thought());
        let Some(work) = chore.filter(|_| self.waiting.is_none()) else {
            return self.cancel_turn().await;
        };
        let Some(turn) = self.turn.take() else {
            return;
        };
        self.feed.keep_draft();
        let aside = Aside {
            work,
            turn,
            answers: std::mem::replace(&mut self.answers, nothing()),
            asked: std::mem::take(&mut self.asked),
            said: std::mem::take(&mut self.said),
            by_claude: self.by_claude,
            by_claude_code: self.by_claude_code,
            phone: self.phone.clone(),
            lang: crate::reply::current(),
            pictured: self.pictured,
        };
        // Další věta na práci může navazovat, i když ještě není hotová.
        self.asked.clone_from(&aside.asked);
        // Poznámka o rozdělaném obrázku o něm mluví stejně jako hotový.
        self.pictured = aside.work.is_drawing();
        self.remember(aside.note(), false);
        self.asides.push(aside);
    }

    /// Claude už chvíli přemýšlí a zatím nic neřekl ani neudělal.
    pub(super) fn long_thought(&self) -> Option<Work> {
        let long = self
            .claude_since
            .is_some_and(|t| t.elapsed() > LONG_THOUGHT);
        let quiet = self.by_claude && self.said.is_empty() && !self.acted;
        (long && quiet && self.turn.is_some() && self.answers.is_empty()).then(|| Work {
            since: self.claude_since.unwrap_or_else(Instant::now),
            ..Work::new(Chore::Claude, &say!("Ptám se Clauda", "Asking Claude"))
        })
    }

    /// Je klid na to vrátit se k odložené práci?
    fn is_free(&self) -> bool {
        self.turn.is_none()
            && self.waiting.is_none()
            && self.game_question.is_none()
            && !self.is_choosing()
            && !self.is_dictating()
            && !self.ear.is_user_talking()
            && self.expects_until.is_none_or(|t| t < Instant::now())
            && !self.speaker.as_ref().is_some_and(Speaker::is_busy)
            && matches!(self.hud.state(), State::Idle | State::Done | State::Error)
    }

    /// Vrátí se k odložené práci: nejdřív k té, která má co říct.
    pub(super) async fn resume(&mut self) {
        if self.asides.is_empty() || !self.is_free() {
            return;
        }
        let ready = self.asides.iter().position(Aside::is_ready);
        // Výsledek zazní i po odpovědi, na rozdělanou se vrací až z klidu.
        if ready.is_none() && self.hud.state() != State::Idle {
            return;
        }
        let mut aside = self.asides.remove(ready.unwrap_or(self.asides.len() - 1));
        self.switch_to(aside.phone.take()).await;
        crate::reply::set(aside.lang);
        let note = aside.note();
        if let Some(at) = self.history.iter().rposition(|e| e.answer == note) {
            self.history.remove(at);
        }
        self.by_claude = aside.by_claude;
        self.acted = false;
        self.claude_since = aside.by_claude.then_some(aside.work.since);
        self.by_claude_code = aside.by_claude_code;
        self.correcting = None;
        self.running = None;
        self.pictured = aside.pictured;
        self.asked = std::mem::take(&mut aside.asked);
        self.said = std::mem::take(&mut aside.said);
        self.answers = std::mem::replace(&mut aside.answers, nothing());
        // Prázdná úloha zůstane na zahození místo té opravdové.
        self.turn = Some(std::mem::replace(
            &mut aside.turn,
            crate::reply::spawn(async { Ok(()) }),
        ));
        self.hud.set(State::Working, &aside.work.label);
        // Zahození odložené práce ruší její úlohu, proto se práce bere ven kusem.
        let work = std::mem::replace(&mut aside.work, Work::new(Chore::Claude, ""));
        self.chore = (work.chore != Chore::Claude).then_some(work);
    }

    /// Všechno, na čem Luna právě dělá, od nejstaršího.
    fn works(&self) -> Vec<&Work> {
        let mut all: Vec<&Work> = self.asides.iter().map(|a| &a.work).collect();
        all.extend(&self.chore);
        all.extend(self.errand.as_ref().and_then(|e| e.shown_work()));
        all.sort_by_key(|w| w.since);
        all
    }

    /// Přehled prací pro okno a telefony. Telefon vidí jen to, o co si řekl sám.
    pub(super) fn show_works(&mut self) {
        let shown = |w: &Work| crate::feed::Work {
            id: w.id,
            label: w.label.clone(),
            progress: w.progress.get(),
            seconds: w.since.elapsed().as_secs(),
        };
        let mut all: Vec<_> = self
            .asides
            .iter()
            .map(|a| (a.phone.clone(), shown(&a.work)))
            .collect();
        if let Some(work) = &self.chore {
            all.push((self.phone.clone(), shown(work)));
        } else if let Some(work) = self.long_thought() {
            // Přemýšlející Claude je práce, až když to trvá.
            all.push((
                self.phone.clone(),
                crate::feed::Work {
                    id: 0,
                    ..shown(&work)
                },
            ));
        }
        if let Some(errand) = &self.errand
            && let Some(work) = errand.shown_work()
        {
            all.push((errand.phone.clone(), shown(work)));
        }
        for (phone, _) in &all {
            if let Some(phone) = phone
                && !self.busy_phones.contains(phone)
            {
                self.busy_phones.push(phone.clone());
            }
        }
        self.busy_phones.retain(|phone| {
            let of_phone = all.iter().filter(|(p, _)| p.as_ref() == Some(phone));
            let works: Vec<_> = of_phone.map(|(_, w)| w.clone()).collect();
            phone.works(&works);
            !works.is_empty()
        });
        // Ukazatel jde s kreslením krok za krokem.
        if let Some(work) = &self.chore
            && self.hud.state() == State::Working
        {
            let text = match work.progress.get() {
                p if p.is_empty() => work.label.clone(),
                p => format!("{} · {p}", work.label),
            };
            if self.hud.text().starts_with(&work.label) && self.hud.text() != text {
                self.hud.set(State::Working, &text);
            }
        }
        self.feed.works(all.into_iter().map(|(_, w)| w).collect());
    }

    /// Telefon smí zastavit jen práci, o kterou si řekl.
    pub(super) async fn stop_work_of(&mut self, line: &Line, id: u64) {
        let aside = self.asides.iter().find(|a| a.work.id == id);
        let errand = self.errand.as_ref().filter(|e| e.work.id == id);
        let owner = match (aside, errand) {
            (Some(aside), _) => aside.phone.as_ref(),
            (None, Some(errand)) => errand.phone.as_ref(),
            (None, None) => self.phone.as_ref(),
        };
        if owner == Some(line) {
            self.stop_work(id).await;
        }
    }

    /// Zastaví jednu práci tlačítkem. Nula je Claude, který právě přemýšlí.
    pub(super) async fn stop_work(&mut self, id: u64) {
        if let Some(at) = self.asides.iter().position(|a| a.work.id == id) {
            let note = self.asides.remove(at).note();
            self.history.retain(|e| e.answer != note);
        } else if self.errand.as_ref().is_some_and(|e| e.work.id == id) {
            self.end_errand();
        } else if self.chore.as_ref().map_or(0, |w| w.id) == id && self.turn.is_some() {
            self.cancel_turn().await;
            self.hud.set(State::Idle, "");
        }
        self.show_works();
    }

    /// Co Luna sama dělá, pro „co se děje na počítači“. `None`, když nic.
    pub(super) fn own_work(&self) -> Option<String> {
        let mut all: Vec<String> = Vec::new();
        let mut paused = None;
        for work in self.works() {
            if let Some(said) = self.told_paused(work) {
                paused = Some(said);
                continue;
            }
            let doing = work.chore.doing().to_string();
            if !all.contains(&doing) {
                all.push(doing);
            }
        }
        match self.tools.timers.all().len() {
            0 => {}
            1 => all.push(say!("hlídám časovač", "watching a timer")),
            _ => all.push(say!("hlídám časovače", "watching timers")),
        }
        let running = (!all.is_empty()).then(|| {
            say!(
                "Já právě {}.",
                "Right now I am {}.",
                crate::doing::listed(&all)
            )
        });
        let said: Vec<String> = running.into_iter().chain(paused).collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// Pozastavený úkol se nevydává za běžící a zazní, jak v něm pokračovat.
    fn told_paused(&self, work: &Work) -> Option<String> {
        let paused = self.errand.as_ref().filter(|e| !e.is_running())?;
        let label = &work.label;
        (paused.work.id == work.id).then(|| {
            say!(
                "{label}. Je pozastavený, řekněte „pokračuj“, nebo „ukonči úkol“.",
                "{label}. It is paused, say “continue” or “end the task”."
            )
        })
    }

    fn told_work(&self, work: &Work) -> String {
        self.told_paused(work).unwrap_or_else(|| work.told())
    }

    /// „Na čem pracuješ?“, „jak je na tom ten obrázek?“
    pub(super) fn tells_works(&mut self, text: &str) -> bool {
        let works = self.works();
        let Some(sure) = asks_about_work(text) else {
            return false;
        };
        let drawing = works.iter().any(|w| w.is_drawing());
        let said = match works[..] {
            [] if !sure => return false,
            [] => say!(
                "Teď na ničem nepracuji.",
                "I am not working on anything now."
            ),
            [work] => self.told_work(work),
            _ => {
                let all: Vec<String> = works.iter().map(|w| self.told_work(w)).collect();
                let count = works.len() as u64;
                let what = plural_of(
                    count,
                    ["věci", "věcech", "věcech"], // jen česky: tvary k české větě
                    ["thing", "things"],
                );
                say!(
                    "Dělám na {count} {what}. {}",
                    "I am working on {count} {what}. {}",
                    all.join(" ")
                )
            }
        };
        self.asked = text.into();
        // I odpověď, jak daleko kreslení je, mluví o obrázku.
        self.pictured = drawing;
        self.finish(&said);
        true
    }

    /// „Přestaň kreslit“, „zruš ten překlad“. Když nic takového neběží, je to jiný povel.
    pub(super) fn stops_aside(&mut self, text: &str) -> bool {
        let last = self.history.last().map(|e| e.answer.clone());
        let found = self
            .asides
            .iter()
            // „Zruš to“ patří tomu, o čem byla řeč naposledy.
            .rposition(|a| is_stop(text, a.work.chore, last == Some(a.note())));
        let Some(at) = found else { return false };
        let said = english_stop(text).unwrap_or(text);
        let all = normalize(said).iter().any(|w| w == "vsechno");
        let gone = match all {
            true => std::mem::take(&mut self.asides),
            false => vec![self.asides.remove(at)],
        };
        for note in gone.iter().map(Aside::note) {
            self.history.retain(|e| e.answer != note);
        }
        self.asked = text.into();
        self.finish(&say!("Dobře, zrušila jsem to.", "Okay, I cancelled it."));
        true
    }

    /// Obrázek, který uživatel právě opravuje, se nedokreslí.
    pub(super) fn drop_last_drawing(&mut self) {
        let recent = |a: &Aside| a.work.chore == Chore::Drawing && a.work.since.elapsed() < RECENT;
        if let Some(at) = self.asides.iter().rposition(recent) {
            let note = self.asides.remove(at).note();
            self.history.retain(|e| e.answer != note);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_about_work_is_recognised() {
        for text in [
            "Na čem pracuješ?",
            "Luno, co teď děláš?",
            "Co děláš",
            "Na čem teď děláš",
        ] {
            assert_eq!(asks_about_work(text), Some(true), "{text}");
        }
        for text in [
            "Jak dlouho ještě?",
            "Už to máš?",
            "Jak je na tom ten obrázek?",
            "Jak to jde?",
        ] {
            assert_eq!(asks_about_work(text), Some(false), "{text}");
        }
        for text in [
            "Co děláš nejraději o víkendu",
            "Na čem pracuje Petr?",
            "Co mám dneska dělat?",
            "Kolik je hodin?",
        ] {
            assert_eq!(asks_about_work(text), None, "{text}");
        }
        let work = Work::new(Chore::Drawing, "Kreslím obrázek: hroch");
        assert_eq!(work.told(), "Kreslím obrázek: hroch.");
        work.progress.set("krok 3 z 8");
        assert_eq!(work.told(), "Kreslím obrázek: hroch. Krok 3 z 8.");
    }

    #[test]
    fn only_a_clear_order_stops_the_work() {
        for (text, chore) in [
            ("Zruš ten obrázek", Chore::Drawing),
            ("Přestaň kreslit", Chore::Drawing),
            ("Zastav kreslení", Chore::Drawing),
            ("Už to nekresli", Chore::Drawing),
            ("Nech toho kreslení", Chore::Drawing),
            ("Zruš ten překlad", Chore::Text),
            ("Přestaň hledat", Chore::Documents),
        ] {
            assert!(is_stop(text, chore, false), "{text}");
        }
        for text in ["Zruš to", "Zastav to prosím", "Zruš všechno"] {
            assert!(is_stop(text, Chore::Drawing, true), "{text}");
            assert!(!is_stop(text, Chore::Drawing, false), "{text}");
        }
        for text in [
            "Pšt",
            "Dost",
            "Stačí",
            "Ticho",
            "Zastav hudbu",
            "Zruš časovač",
            "Kolik je hodin",
            "Nepřestávej kreslit",
            "Jak dlouho ještě budeš kreslit ten obrázek",
        ] {
            assert!(!is_stop(text, Chore::Drawing, true), "{text}");
        }
    }

    #[test]
    fn every_work_is_stopped_in_english() {
        for (text, chore) in [
            ("stop searching", Chore::Documents),
            ("Cancel the search.", Chore::Documents),
            ("cancel that translation", Chore::Text),
            ("stop translating, please", Chore::Text),
        ] {
            assert!(is_stop(text, chore, false), "{text}");
        }
        for text in ["cancel it", "Stop that.", "cancel everything"] {
            assert!(is_stop(text, Chore::Documents, true), "{text}");
            assert!(!is_stop(text, Chore::Documents, false), "{text}");
        }
        for text in ["don't stop searching", "do not cancel it"] {
            assert!(!is_stop(text, Chore::Documents, true), "{text}");
        }
    }

    #[test]
    fn work_is_stopped_in_english() {
        for text in ["stop drawing", "Cancel that picture."] {
            assert!(is_stop(text, Chore::Drawing, false), "{text}");
        }
        assert!(!is_stop("don't stop drawing", Chore::Drawing, true));
        assert_eq!(asks_about_work("What are you working on?"), Some(true));
    }
}
