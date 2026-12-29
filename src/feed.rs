//! Co se děje, pro okno Luny: rozhovor, poznámky, chyby a čekající otázka.
//! Je jen v paměti, trvalý záznam vede [`crate::db`].

use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};

use crate::{clock::Now, form::Form, plan, reply::Lang};

const MOST: usize = 500;
/// Kolik posledních obrázků zůstane v paměti. Na disku jsou všechny.
const PICTURES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    User,
    /// Uživatel z telefonu.
    Phone,
    Luna,
    /// Nakreslený obrázek, text je jeho popis.
    Picture,
    Note,
    Problem,
}

/// Obrázek v rozhovoru.
#[derive(Clone)]
pub struct Picture {
    /// Okno podle něj pozná, že ho už má připravený.
    pub id: usize,
    pub png: Arc<Vec<u8>>,
    /// Kde leží, když se ho podařilo uložit.
    pub path: Option<String>,
    /// Popis obrázku, u grafu i s hodnotami. Prázdný: popisem je text položky.
    pub about: String,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}, {:?})", self.id, self.path)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub text: String,
    pub time: String,
    /// Odpovídal Claude?
    pub by_claude: bool,
    /// Odpověď od modelu, značky v ní jsou formátování. Jinde patří k textu.
    pub formatted: bool,
    pub picture: Option<Picture>,
    /// Anglické znění poznámky a chyby. Ostatní záznamy ho nemají.
    pub english: Option<String>,
}

impl Entry {
    /// Znění v současné řeči, bez anglického znění to uložené.
    pub fn shown(&self) -> &str {
        match (crate::reply::current(), &self.english) {
            (Lang::En, Some(english)) => english,
            _ => &self.text,
        }
    }
}

/// Otázka na svolení, kterou jde potvrdit i tlačítkem.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub id: u64,
    pub text: String,
    /// Přesné znění příkazu.
    pub detail: Option<String>,
    /// Hlasem na ni nestačí „ano“.
    pub firm: bool,
    /// Jde povolit i napříště.
    pub can_last: bool,
}

/// Dlouhá práce, na které Luna právě dělá.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub id: u64,
    pub label: String,
    /// „krok 3 z 8“, prázdné: neví se.
    pub progress: String,
    pub seconds: u64,
}

/// Úkol na víc kroků, jak ho ukazuje okno.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub id: u64,
    /// `id` řádku úkolu v [`Work`].
    pub work: u64,
    pub steps: Vec<(String, plan::State)>,
    pub phase: PlanPhase,
    /// Proč úkol stojí.
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlanPhase {
    Offered,
    Running,
    Paused,
}

#[derive(Default)]
struct Inner {
    entries: VecDeque<Entry>,
    /// Kolik záznamů celkem přibylo, i těch už zahozených.
    count: usize,
    /// Od kterého záznamu trvá anonymní režim.
    private: Option<usize>,
    /// Kolikátý záznam model teprve píše. Mezitím může přibýt upozornění.
    draft: Option<usize>,
    question: Option<Question>,
    questions: u64,
    works: Vec<Work>,
    plan: Option<Plan>,
    /// Otevřený formulář a hláška pod ním.
    form: Option<(Form, String)>,
}

impl Inner {
    /// Kde mezi záznamy je rozepsaná odpověď.
    fn draft_at(&self) -> Option<usize> {
        self.entries.len().checked_sub(self.count - self.draft? + 1)
    }
}

#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<Inner>>);

static SHARED: LazyLock<Feed> = LazyLock::new(Feed::default);

/// Záznam, do kterého píší všechny části programu.
pub fn shared() -> Feed {
    SHARED.clone()
}

impl Feed {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap()
    }

    /// Nový přehled běžících prací.
    pub fn works(&self, works: Vec<Work>) {
        self.lock().works = works;
    }

    pub fn working(&self) -> Vec<Work> {
        self.lock().works.clone()
    }

    pub fn set_plan(&self, plan: Option<Plan>) {
        self.lock().plan = plan;
    }

    pub fn plan(&self) -> Option<Plan> {
        self.lock().plan.clone()
    }

    pub fn set_form(&self, form: Option<(Form, String)>) {
        self.lock().form = form;
    }

    pub fn form(&self) -> Option<(Form, String)> {
        self.lock().form.clone()
    }

    pub fn push(&self, kind: Kind, text: &str) {
        self.add(kind, text, false, None);
    }

    /// Poznámka nebo chyba v obou jazycích.
    pub fn both(&self, kind: Kind, text: &str, english: &str) {
        self.add(kind, text, false, Some(english.trim().into()));
    }

    fn add(&self, kind: Kind, text: &str, by_claude: bool, english: Option<String>) {
        let mut inner = self.lock();
        let text = text.trim();
        // Stejná chyba se umí opakovat každou vteřinu.
        let again = kind == Kind::Problem
            && inner
                .entries
                .back()
                .is_some_and(|e| e.kind == kind && e.text == text);
        if text.is_empty() || again {
            return;
        }
        inner.entries.push_back(Entry {
            kind,
            text: text.into(),
            time: Now::local().time(),
            by_claude,
            formatted: false,
            picture: None,
            english,
        });
        inner.count += 1;
        if inner.entries.len() > MOST {
            inner.entries.pop_front();
        }
    }

    /// Kolik záznamů zatím přibylo, viz [`Self::since`].
    pub fn mark(&self) -> usize {
        self.lock().count
    }

    /// Co přibylo od `mark`.
    pub fn since(&self, mark: usize) -> Vec<Entry> {
        let inner = self.lock();
        let new = inner.count.saturating_sub(mark);
        let old = inner.entries.len().saturating_sub(new);
        inner.entries.iter().skip(old).cloned().collect()
    }

    pub fn picture(&self, what: &str, png: &Arc<Vec<u8>>, path: Option<String>, about: String) {
        self.push(Kind::Picture, what);
        let mut inner = self.lock();
        let id = inner.count;
        if let Some(last) = inner.entries.back_mut() {
            let png = Arc::clone(png);
            last.picture = Some(Picture {
                id,
                png,
                path,
                about,
            });
        }
        let shown = inner.entries.iter_mut().rev();
        let old = shown.filter(|e| e.picture.is_some()).skip(PICTURES);
        old.for_each(|e| e.picture = None);
    }

    /// Věta Luny. `follows` znamená, že pokračuje v rozdělané odpovědi.
    pub fn answer(&self, text: &str, by_claude: bool, follows: bool) {
        if follows
            && let Some(last) = self.lock().entries.back_mut()
            && last.kind == Kind::Luna
        {
            last.text = format!("{} {}", last.text, text.trim());
            return;
        }
        self.add(Kind::Luna, text, by_claude, None);
    }

    /// Kus odpovědi od modelu, viz [`crate::markdown::Pieces`].
    pub fn reply(&self, piece: &str, by_claude: bool, follows: bool) {
        if !follows
            || self
                .lock()
                .entries
                .back()
                .is_none_or(|last| last.kind != Kind::Luna)
        {
            self.add(Kind::Luna, piece, by_claude, None);
        } else if let Some(last) = self.lock().entries.back_mut() {
            last.text = crate::markdown::add(&last.text, piece);
        }
        if let Some(last) = self.lock().entries.back_mut() {
            last.formatted = last.kind == Kind::Luna;
        }
    }

    /// Poslední odpověď i s formátováním, když je to ta, která zazněla jako `plain`.
    pub fn formatted(&self, plain: &str) -> Option<String> {
        let inner = self.lock();
        let last = inner.entries.iter().rev().find(|e| e.kind == Kind::Luna)?;
        // Do historie smí jen totéž, co zaznělo. Soukromý text se místo toho zapisuje poznámkou
        // a odpověď, kterou v okně něco rozdělilo, by nebyla celá.
        let bare = |text: &str| text.split_whitespace().collect::<String>();
        let whole = bare(&crate::markdown::plain(&last.text)) == bare(plain);
        (last.formatted && whole).then(|| last.text.clone())
    }

    /// Ukáže dřívější rozhovor místo toho, co je v okně teď.
    pub fn restore(&self, entries: Vec<Entry>) {
        self.clear();
        let mut inner = self.lock();
        inner.count += entries.len();
        inner.entries.extend(entries);
    }

    /// Kus odpovědi, kterou model teprve píše. Celou ji nahradí [`Self::drop_draft`]
    /// a [`Self::reply`].
    pub fn draft(&self, piece: &str) {
        let mut inner = self.lock();
        if let Some(at) = inner.draft_at() {
            inner.entries[at].text += piece;
            return;
        }
        drop(inner);
        if !piece.trim().is_empty() {
            self.reply(piece, false, false);
            let mut inner = self.lock();
            inner.draft = Some(inner.count);
            if let Some(last) = inner.entries.back_mut() {
                // Mezera na konci patří před další kus.
                last.text = piece.trim_start().into();
            }
        }
    }

    /// Rozepsaná odpověď zmizí, přijde místo ní celá nebo jiná.
    pub fn drop_draft(&self) {
        let mut inner = self.lock();
        if let Some(at) = inner.draft_at() {
            inner.entries.remove(at);
            let gone = inner.draft.unwrap_or_default();
            inner.count -= 1;
            inner.private = inner.private.map(|from| from - usize::from(gone <= from));
        }
        inner.draft = None;
    }

    /// Uživatel odpověď přerušil. Co je napsané, zůstane.
    pub fn keep_draft(&self) {
        self.lock().draft = None;
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.lock().entries.iter().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().entries.is_empty()
    }

    pub fn clear(&self) {
        let mut inner = self.lock();
        inner.entries.clear();
        inner.draft = None;
    }

    /// Začal anonymní režim.
    pub fn hide_from_now(&self) {
        let mut inner = self.lock();
        inner.private = Some(inner.count);
    }

    /// Anonymní režim skončil, co v něm zaznělo, zmizí.
    pub fn forget_hidden(&self) {
        let mut inner = self.lock();
        if let Some(from) = inner.private.take() {
            let hidden = inner.count - from;
            let keep = inner.entries.len().saturating_sub(hidden);
            inner.entries.truncate(keep);
        }
    }

    pub fn ask(&self, text: &str, detail: Option<&str>, can_last: bool, firm: bool) {
        let mut inner = self.lock();
        inner.questions += 1;
        inner.question = Some(Question {
            id: inner.questions,
            text: text.into(),
            detail: detail.map(Into::into),
            firm,
            can_last,
        });
    }

    pub fn question(&self) -> Option<Question> {
        self.lock().question.clone()
    }

    /// Otázka už neplatí, ať k ní okno nenabízí tlačítka.
    pub fn settled(&self) {
        self.lock().question = None;
    }
}

/// Chyba do konzole i do okna: `problem!("česky {e:#}"; "English {e:#}")`. Konzole dostane
/// češtinu. Jediné znění smí mít jen text bez písmen mimo závorky.
#[macro_export]
macro_rules! problem {
    ($only:literal) => {{
        let text = format!($only);
        eprintln!("! {text}");
        $crate::feed::shared().push($crate::feed::Kind::Problem, &text);
    }};
    ($cs:literal; $en:literal) => {{
        let text = format!($cs);
        eprintln!("! {text}");
        $crate::feed::shared().both($crate::feed::Kind::Problem, &text, &format!($en));
    }};
}

/// Poznámka do konzole i do okna, tvary jako [`problem!`].
#[macro_export]
macro_rules! note {
    ($only:literal) => {{
        let text = format!($only);
        println!("{text}");
        $crate::feed::shared().push($crate::feed::Kind::Note, &text);
    }};
    ($cs:literal; $en:literal) => {{
        let text = format!($cs);
        println!("{text}");
        $crate::feed::shared().both($crate::feed::Kind::Note, &text, &format!($en));
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(feed: &Feed) -> Vec<String> {
        feed.entries().into_iter().map(|e| e.text).collect()
    }

    #[test]
    fn only_what_was_said_keeps_its_formatting() {
        let feed = Feed::default();
        feed.reply("Stačí **dva kroky**:", true, false);
        feed.reply("\n\n1. Otevřete složku.", true, true);
        let said = "Stačí dva kroky: Otevřete složku. ";
        assert!(feed.formatted(said).unwrap().contains("**dva kroky**"));
        assert_eq!(feed.formatted("Přečetla jsem vám zprávu."), None);
    }

    #[test]
    fn note_is_logged_in_czech_and_shown_in_both() {
        use crate::reply::{Lang, within};
        let n = 7;
        crate::note!("Zkouška obou znění {n}."; "Both languages, test {n}.");
        let entries = shared().entries();
        let note = entries.iter().find(|e| e.text == "Zkouška obou znění 7.");
        let note = note.expect("poznámka v záznamu");
        assert_eq!(note.english.as_deref(), Some("Both languages, test 7."));
        assert_eq!(note.shown(), "Zkouška obou znění 7.");
        within(Lang::En, || {
            assert_eq!(note.shown(), "Both languages, test 7.")
        });
        // Stejná chyba po sobě se dál zahodí.
        let feed = Feed::default();
        feed.both(Kind::Problem, "nejde to", "it fails");
        feed.both(Kind::Problem, "nejde to", "it fails");
        assert_eq!(texts(&feed), ["nejde to"]);
        // Poznámka ze starší historie se ukáže, jak byla uložená.
        feed.push(Kind::Note, "Znovu spuštěno");
        let old = feed.entries().pop().unwrap();
        within(Lang::En, || assert_eq!(old.shown(), "Znovu spuštěno"));
    }

    #[test]
    fn sentences_join_and_private_talk_disappears() {
        let feed = Feed::default();
        feed.push(Kind::User, "Ahoj");
        feed.answer("Dobrý den.", false, false);
        feed.answer("Co potřebujete?", false, true);
        feed.push(Kind::Problem, "nejde to");
        feed.push(Kind::Problem, "nejde to");
        let before = ["Ahoj", "Dobrý den. Co potřebujete?", "nejde to"];
        assert_eq!(texts(&feed), before);
        feed.hide_from_now();
        feed.push(Kind::User, "tajné");
        feed.answer("Nikomu to neřeknu.", true, false);
        feed.forget_hidden();
        assert_eq!(texts(&feed), before);
        // Bez anonymního režimu není co zapomínat.
        feed.forget_hidden();
        assert_eq!(texts(&feed), before);
    }

    #[test]
    fn pictures_stay_apart_and_old_ones_are_let_go() {
        let feed = Feed::default();
        feed.answer("Kreslím.", false, false);
        for i in 0..=PICTURES {
            feed.picture(&format!("hroch {i}"), &Arc::default(), None, String::new());
        }
        feed.answer("Hotovo.", false, true);
        let entries = feed.entries();
        assert_eq!(entries[1].text, "hroch 0");
        assert_eq!(entries[1].picture, None);
        let last = &entries[PICTURES + 1];
        assert!(last.picture.is_some() && last.kind == Kind::Picture);
        assert_eq!(entries[PICTURES + 2].text, "Hotovo.");
    }

    #[test]
    fn old_entries_are_dropped_even_in_private() {
        let feed = Feed::default();
        for i in 0..MOST - 1 {
            feed.push(Kind::Note, &i.to_string());
        }
        feed.hide_from_now();
        for _ in 0..10 {
            feed.push(Kind::User, "tajné");
        }
        assert_eq!(feed.entries().len(), MOST);
        feed.forget_hidden();
        assert!(!texts(&feed).contains(&"tajné".to_string()));
        assert_eq!(feed.entries().len(), MOST - 10);
    }

    #[test]
    fn draft_grows_and_gives_way_to_the_whole_answer() {
        let feed = Feed::default();
        let texts = || -> Vec<String> { feed.entries().into_iter().map(|e| e.text).collect() };
        feed.push(Kind::User, "Napiš funkci");
        feed.hide_from_now();
        for piece in ["\n", "Stačí ", "```rust\nfn", " f() {}"] {
            feed.draft(piece);
        }
        assert_eq!(texts(), ["Napiš funkci", "Stačí ```rust\nfn f() {}"]);
        assert!(feed.entries()[1].formatted);
        feed.drop_draft();
        feed.reply("Celá odpověď", false, false);
        // Podruhé už není co zahodit.
        feed.drop_draft();
        assert_eq!(texts(), ["Napiš funkci", "Celá odpověď"]);
        // Upozornění uprostřed psaní odpověď nerozdělí.
        feed.draft("Nedo");
        feed.push(Kind::Problem, "chyba");
        feed.draft("psaná");
        assert_eq!(texts()[2..], ["Nedopsaná", "chyba"]);
        feed.drop_draft();
        assert_eq!(texts()[2..], ["chyba"]);
        feed.draft("Přerušená");
        feed.keep_draft();
        feed.draft("Další");
        assert_eq!(texts()[2..], ["chyba", "Přerušená", "Další"]);
        // Rozepsané kusy počítání anonymního režimu nerozhodí.
        feed.forget_hidden();
        assert_eq!(texts(), ["Napiš funkci"]);
    }
}
