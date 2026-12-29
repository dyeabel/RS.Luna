//! Drobná práce pro místní model, když je zrovna načtený a nikdo nic nechce: shrnout starší
//! část dlouhého rozhovoru a dát rozhovorům názvy.

use super::*;

/// Po kolika sekundách ticha se s ní smí začít.
const CALM: Duration = Duration::from_secs(8);
/// Když pojmenovat není co, stačí se podívat zase za chvíli.
const NAMED: Duration = Duration::from_secs(60);
/// Kolik výměn se shrnuje najednou a od kolika se to vyplatí.
const BATCH: usize = 8;
const WORTH: usize = 3;
/// Kolik nejnovějších výměn se ze starého rozhovoru ještě projde.
pub(super) const KEPT: usize = 60;
/// Co se ještě nestihlo shrnout, dostane model zkrácené: kolik výměn a kolik znaků.
const RAW: usize = 8;
const SAID: usize = 160;
const ANSWER: usize = 220;

/// Starší část rozhovoru, která se už do [`HISTORY`] nevejde.
#[derive(Default)]
pub(super) struct Earlier {
    gist: String,
    /// Výměny, které v souhrnu ještě nejsou, nejstarší první.
    fresh: Vec<(String, String)>,
    /// Ví o ní i Claude?
    pub told_claude: bool,
}

impl Earlier {
    pub fn add(&mut self, older: impl IntoIterator<Item = Exchange>) {
        if self.gist.is_empty() && self.fresh.is_empty() {
            self.told_claude = true;
        }
        for e in older {
            // Kód uživatele smí vidět jen model na vývoj.
            if !e.private {
                self.told_claude &= e.told_claude;
                self.fresh.push((e.question, e.answer));
            }
        }
        let extra = self.fresh.len().saturating_sub(KEPT);
        self.fresh.drain(..extra);
    }

    /// Co má model o začátku rozhovoru vědět.
    pub fn text(&self) -> String {
        let last = self.fresh.len().saturating_sub(RAW);
        let mut text = self.gist.clone();
        for line in self.fresh[last..].iter().map(written) {
            if !text.is_empty() {
                text.push('\n');
            }
            text += &line;
        }
        text
    }
}

fn written((said, answer): &(String, String)) -> String {
    let cut = |text: &str, most: usize| {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        line.chars().take(most).collect::<String>()
    };
    format!(
        "Uživatel: {}\nLuna: {}", // jen česky: shrnutí pro modely
        cut(said, SAID),
        cut(answer, ANSWER)
    )
}

pub(super) enum Done {
    /// Nový souhrn a kolik výměn do něj přibylo.
    Gist(Option<String>, usize),
    /// Dostal některý rozhovor název?
    Named(bool),
}

impl Assistant {
    /// Zapomene na rozhovor, který skončil. Rozdělaný souhrn by patřil k němu.
    pub(super) fn forget_earlier(&mut self) {
        self.earlier = Earlier::default();
        if let Some(job) = self.tidying.take() {
            job.abort();
        }
    }

    /// Po delší odmlce už další věta na poslední odpověď nenavazuje. O čem byla řeč, model ví
    /// dál, dokud neskončí celý rozhovor.
    pub(super) fn let_go(&mut self) {
        let quiet = self.last_exchange.elapsed();
        if quiet > FORGET_HISTORY {
            let older = std::mem::take(&mut self.history);
            self.earlier.add(older);
        }
        if quiet > Duration::from_secs(history::PAUSE.unsigned_abs()) {
            self.forget_earlier();
        }
    }

    pub(super) async fn tidy_up(&mut self, quiet: bool) {
        if let Some(job) = self.tidying.take_if(|job| job.is_finished()) {
            match job.await {
                Ok(Done::Gist(gist, count)) => {
                    // Nepovedený souhrn se nezkouší pořád dokola, výměny jen propadnou.
                    self.earlier.fresh.drain(..count);
                    if let Some(gist) = gist {
                        self.earlier.gist = gist;
                    }
                }
                Ok(Done::Named(true)) => {}
                Ok(Done::Named(false)) => self.named_at = Some(Instant::now()),
                Err(e) if e.is_panic() => crate::problem!("souhrn: {e}"; "summary: {e}"),
                Err(_) => {}
            }
        }
        if self.turn.is_some() {
            // Model teď patří uživateli.
            if let Some(job) = self.tidying.take() {
                job.abort();
            }
            return;
        }
        if !quiet
            || self.tidying.is_some()
            || self.last_exchange.elapsed() < CALM
            || self.router.phase() != crate::router::Phase::Ready
        {
            return;
        }
        if self.earlier.fresh.len() >= WORTH {
            let batch: Vec<_> = self.earlier.fresh.iter().take(BATCH).collect();
            let (count, gist) = (batch.len(), self.earlier.gist.clone());
            let lines: Vec<String> = batch.into_iter().map(written).collect();
            let router = self.router.clone();
            self.tidying = Some(crate::reply::spawn(async move {
                Done::Gist(router.sum_up_talk(&gist, &lines.join("\n")).await, count)
            }));
        } else if self.named_at.is_none_or(|at| at.elapsed() > NAMED) {
            let (db, router) = (self.tools.db.clone(), self.router.clone());
            self.tidying = Some(crate::reply::spawn(async move {
                let named = history::labels::name_next(&db, &router).await;
                Done::Named(named.unwrap_or_else(|e| {
                    crate::problem!("název rozhovoru: {e:#}"; "conversation title: {e:#}");
                    false
                }))
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(n: usize, private: bool) -> Exchange {
        Exchange {
            pictured: false,
            question: format!("otázka {n}"),
            answer: format!("odpověď {n}"),
            told_claude: n == 0,
            private,
        }
    }

    #[test]
    fn older_part_is_known_even_before_it_is_summed_up() {
        let mut earlier = Earlier {
            told_claude: true,
            ..Earlier::default()
        };
        earlier.add([exchange(0, false), exchange(1, true)]);
        assert!(earlier.told_claude);
        assert_eq!(earlier.text(), "Uživatel: otázka 0\nLuna: odpověď 0");
        earlier.add((2..100).map(|n| exchange(n, false)));
        assert!(!earlier.told_claude);
        assert_eq!(earlier.fresh.len(), KEPT);
        earlier.gist = "Mluvili o Itálii.".into();
        let text = earlier.text();
        assert!(text.starts_with("Mluvili o Itálii.\nUživatel: otázka 92\n"));
        assert!(text.ends_with("odpověď 99"));
    }

    /// Opravdový model podle nastavení ve složce LUNA_DATA, jen na vyžádání.
    #[tokio::test]
    #[ignore = "potřebuje místní model"]
    async fn real_model_keeps_the_beginning_in_mind() {
        let data = std::path::PathBuf::from(std::env::var("LUNA_DATA").unwrap());
        let router = Router::new(Store::open(&data.join("nastaveni.toml")).unwrap(), || false);
        router.loaded().await;
        router.wake();
        router.loaded().await;
        let talk = [
            (
                "chci jet v červnu na dovolenou, máme rozpočet čtyřicet tisíc",
                "To zní dobře. Láká vás spíš moře, nebo hory?",
            ),
            (
                "moře, ale nechci letět, dcera Eliška se bojí",
                "Autem je blízko Chorvatsko nebo Itálie, do Istrie je to asi osm hodin.",
            ),
            (
                "co třeba Rovinj",
                "Rovinj je krásné historické město, pláže jsou kamenité a ubytování v červnu stojí asi dva tisíce za noc.",
            ),
            (
                "a písečná pláž tam není?",
                "V Rovinji ne. Písek najdete v Medulinu, je to půl hodiny jízdy.",
            ),
            (
                "dobře, bereme Medulin, od čtrnáctého června na osm nocí",
                "Osm nocí v Medulinu vyjde zhruba na šestnáct tisíc.",
            ),
            (
                "co si máme zabalit pro psa",
                "Očkovací průkaz, náhubek, vodítko, misku a krmivo na celý pobyt.",
            ),
            (
                "jak dlouho se peče bábovka",
                "Asi padesát minut na sto sedmdesát stupňů.",
            ),
            ("a kolik do ní dát mouky", "Tři sta gramů polohrubé."),
            (
                "jaký je rozdíl mezi polohrubou a hladkou",
                "Hladká je jemnější a hodí se na krémy a litá těsta.",
            ),
            (
                "proč je nebe modré",
                "Vzduch rozptyluje modré světlo víc než červené.",
            ),
            (
                "a proč je západ červený",
                "Světlo jde delší vrstvou vzduchu a modrá se cestou vytratí.",
            ),
            ("kolik váží slon", "Africký slon váží kolem šesti tun."),
        ];
        let mut earlier = Earlier::default();
        for part in talk.chunks(BATCH) {
            let part: Vec<_> = part
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect();
            let lines: Vec<String> = part.iter().map(written).collect();
            let start = Instant::now();
            let gist = router.sum_up_talk(&earlier.gist, &lines.join("\n")).await;
            earlier.gist = gist.unwrap();
            println!("== souhrn za {:?}\n{}", start.elapsed(), earlier.gist);
        }
        let talk = crate::router::Talk {
            earlier: earlier.text(),
            history: vec![(
                "kolik váží nosorožec".into(),
                "Nosorožec tuponosý váží přes dvě tuny.".into(),
            )],
            ..Default::default()
        };
        for question in [
            "kam že to nakonec jedeme na dovolenou?",
            "vrátím se k té dovolené, kolik nám zbude z rozpočtu po zaplacení ubytování?",
            "kdo se u nás bojí létat?",
            "od kdy tam máme být?",
            "co nám v tom Medulinu bude stát ubytování?",
            "je v Medulinu nějaké akvárium?",
            "kolik stojí mouka v obchodě?",
            "kdy mám zubaře?",
            "jaké bude v Istrii počasí?",
            "kolik váží žirafa",
            "jaké je hlavní město Peru?",
        ] {
            let start = Instant::now();
            let said = router.decide(question, &talk).await;
            println!("== {question} ({:?})\n{said:?}", start.elapsed());
        }
        for lines in [
            "- proč mi nejde tisk\n  Zkontrolujte, jestli je tiskárna zapnutá.\n- svítí na ní oranžová kontrolka\n  To bývá zaseknutý papír nebo prázdný toner.\n",
            "- ahoj luno, jak se máš\n  Mám se dobře, a vy?\n- jde to, mám hodně práce\n  Tak ať to rychle uteče.\n",
            "- nakresli hrocha s vánoční čepicí\n  Obrázek je hotový.\n- a teď ještě s dárkem\n  Obrázek je hotový.\n",
            "- how do I reverse a list in Python\n  Use list.reverse() or slicing.\n- and a string?\n  Use slicing with a negative step.\n",
            "- připomeň mi v pět zubaře\n  Připomenu dnes v 17:00: zubař.\n- co mám zítra\n  Zítra máte v devět poradu.\n",
        ] {
            println!("== název: {:?}", router.name_talk(lines).await);
        }
        router.stop();
    }
}
