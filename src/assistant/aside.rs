//! Dlouhá práce stranou. Kreslení, překlad nebo hledání v dokumentech další věta ani „pšt“
//! nezahodí: běží dál a výsledek zazní, až bude klid. Zastaví ji jen výslovné přání.
//!
//! Klikání a psaní v oknech sem nepatří, tam musí slovo uživatele zabrat hned. Claude tu je,
//! jen když přemýšlí déle a ještě nic neudělal ani neřekl: na čerstvou otázku se totiž
//! navazuje, když uživatel ještě nedomluvil.

use super::*;

/// Jak dlouho po odložení obrázku je další věta o obrázku jeho oprava.
const RECENT: Duration = Duration::from_secs(40);
/// Jak dlouho Claude přemýšlí, než je z toho práce, kterou další věta nezahodí.
const LONG_THOUGHT: Duration = Duration::from_secs(8);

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
}

impl Chore {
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
        }
    }
}

/// Práce, která běží vedle rozhovoru, i s tím, co k ní rozhovor věděl.
pub(super) struct Aside {
    chore: Chore,
    label: String,
    turn: JoinHandle<Result<()>>,
    answers: mpsc::UnboundedReceiver<Event>,
    asked: String,
    said: String,
    by_claude: bool,
    by_claude_code: bool,
    phone: Option<Line>,
    since: Instant,
}

impl Aside {
    /// Má už co říct?
    fn is_ready(&self) -> bool {
        !self.answers.is_empty() || self.turn.is_finished()
    }

    /// Co o práci zatím stojí v rozhovoru.
    fn note(&self) -> String {
        format!("{} (ještě na tom pracuji)", self.label)
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        self.turn.abort();
    }
}

/// Chce uživatel zastavit práci? `about`: řeč je o ní, takže stačí „zruš to“. Samotné „dost“
/// nebo „pšt“ Lunu jen ztiší.
fn is_stop(text: &str, chore: Chore, about: bool) -> bool {
    let words = normalize(text);
    let starts = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    let is = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let refuses = [
        "nekresl", "negener", "nehled", "neprekl", "necti", "nemaluj",
    ];
    let ends = starts(&["zrus", "zastav", "prestan", "ukonc", "prerus"])
        || is(&["nech", "nechte", "stopni"])
        || starts(&refuses);
    let named = starts(chore.words());
    let it = about && words.len() <= 4 && is(&["to", "ho", "tohle", "toho", "vsechno"]);
    ends && (named || it)
}

impl Assistant {
    /// Uvolní místo další větě. Dlouhá práce pokračuje stranou, ostatní končí.
    pub(super) async fn make_way(&mut self) {
        let chore = self.chore.take().or_else(|| self.long_thought());
        let Some((chore, label)) = chore.filter(|_| self.waiting.is_none()) else {
            return self.cancel_turn().await;
        };
        let Some(turn) = self.turn.take() else {
            return;
        };
        self.feed.keep_draft();
        let aside = Aside {
            chore,
            label,
            turn,
            answers: std::mem::replace(&mut self.answers, nothing()),
            asked: std::mem::take(&mut self.asked),
            said: std::mem::take(&mut self.said),
            by_claude: self.by_claude,
            by_claude_code: self.by_claude_code,
            phone: self.phone.clone(),
            since: Instant::now(),
        };
        // Další věta na práci může navazovat, i když ještě není hotová.
        self.asked.clone_from(&aside.asked);
        self.remember(aside.note(), false);
        self.asides.push(aside);
    }

    /// Claude už chvíli přemýšlí a zatím nic neřekl ani neudělal.
    pub(super) fn long_thought(&self) -> Option<(Chore, String)> {
        let long = self
            .claude_since
            .is_some_and(|t| t.elapsed() > LONG_THOUGHT);
        let quiet = self.by_claude && self.said.is_empty() && !self.acted;
        (long && quiet && self.turn.is_some() && self.answers.is_empty())
            .then(|| (Chore::Claude, "Ptám se Clauda".into()))
    }

    /// Je klid na to vrátit se k odložené práci?
    fn is_free(&self) -> bool {
        self.turn.is_none()
            && self.waiting.is_none()
            && self.game_question.is_none()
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
        let note = aside.note();
        if let Some(at) = self.history.iter().rposition(|e| e.answer == note) {
            self.history.remove(at);
        }
        self.by_claude = aside.by_claude;
        self.acted = false;
        self.claude_since = aside.by_claude.then_some(aside.since);
        self.by_claude_code = aside.by_claude_code;
        self.correcting = None;
        self.running = None;
        self.asked = std::mem::take(&mut aside.asked);
        self.said = std::mem::take(&mut aside.said);
        self.answers = std::mem::replace(&mut aside.answers, nothing());
        // Prázdná úloha zůstane na zahození místo té opravdové.
        self.turn = Some(std::mem::replace(
            &mut aside.turn,
            tokio::spawn(async { Ok(()) }),
        ));
        self.hud.set(State::Working, &aside.label);
        let label = std::mem::take(&mut aside.label);
        self.chore = (aside.chore != Chore::Claude).then_some((aside.chore, label));
    }

    /// „Přestaň kreslit“, „zruš ten překlad“. Když nic takového neběží, je to jiný povel.
    pub(super) fn stops_aside(&mut self, text: &str) -> bool {
        let last = self.history.last().map(|e| e.answer.clone());
        let found = self
            .asides
            .iter()
            // „Zruš to“ patří tomu, o čem byla řeč naposledy.
            .rposition(|a| is_stop(text, a.chore, last == Some(a.note())));
        let Some(at) = found else { return false };
        let all = normalize(text).iter().any(|w| w == "vsechno");
        let gone = match all {
            true => std::mem::take(&mut self.asides),
            false => vec![self.asides.remove(at)],
        };
        for note in gone.iter().map(Aside::note) {
            self.history.retain(|e| e.answer != note);
        }
        self.asked = text.into();
        self.finish("Dobře, zrušila jsem to.");
        true
    }

    /// Obrázek, který uživatel právě opravuje, se nedokreslí.
    pub(super) fn drop_last_drawing(&mut self) {
        let recent = |a: &Aside| a.chore == Chore::Drawing && a.since.elapsed() < RECENT;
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
}
