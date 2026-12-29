//! Co se stane s větou, kterou Luna slyšela.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::{
    numbers::{self, End},
    tools::{Guess, NUMBERS_FOR, Offer, Place, Screen, Told},
};

/// Co se z odpovědi s kódem uživatele dozví běžný model.
// jen česky: poznámka pro modely
const PRIVATE_ANSWER: &str = "(radila jsem s kódem)";

impl Assistant {
    /// Je to souhlas s otázkou, která teď čeká?
    fn agrees(&self, text: &str) -> bool {
        is_consent(text) || self.waiting.is_some() && is_repeated(text, &self.pending)
    }

    /// Povoluje větou něco někdo, v kom Luna uživatele nepoznala? Otázka pak platí dál.
    pub(super) fn is_doubtful(&mut self, text: &str) -> bool {
        let whose = match self.spoken.and_then(|s| s.whose) {
            None | Some(Whose::Owner) => return false,
            Some(whose) => whose,
        };
        let offered = self.errand.as_ref().is_some_and(|e| !e.is_started());
        let asked = self.waiting.is_some() || self.game_question.is_some() || offered;
        // Zavíraná aplikace dostane odpověď, kdykoli nečeká otázka na svolení, i vedle nabídky.
        let dialog = self.waiting.is_none() && self.tools.is_dialog_reply(text);
        if !dialog && !(asked && self.agrees(text)) {
            return false;
        }
        self.tools.db.record("uživatel", text); // jen česky: druh záznamu
        if let Some((_, until)) = &mut self.game_question {
            *until = Instant::now() + Reply::CONFIRM_WINDOW;
        }
        let key = crate::keys::key_name(&self.store.get().klavesa).to_string();
        self.speak(&match whose {
            Whose::Other => say!(
                "Tohle smíte povolit jen vy a hlas mi nesedí. \
                 Jestli jste to vy, podržte {key} a řekněte to znovu.",
                "Only you can allow this and the voice does not match. \
                 If it is you, hold {key} and say it again."
            ),
            _ if !dialog => say!(
                "Z krátkého slova vás po hlase nepoznám. \
                 Řekněte prosím: Souhlasím, Luno, udělej to.",
                "I cannot recognize your voice from a short word. \
                 Please say: I agree, Luna, do it."
            ),
            _ => say!(
                "Z krátkého slova vás po hlase nepoznám. Řekněte to prosím celou větou.",
                "I cannot recognize your voice from a short word. Please say it as a whole sentence."
            ),
        });
        self.hud.set(
            State::Confirm,
            &say!("nepoznala jsem váš hlas", "I did not recognize your voice"),
        );
        true
    }

    pub(super) async fn hear(&mut self, text: &str) {
        let (spoken, started) = (self.spoken.take(), Instant::now());
        let stranger = spoken.and_then(|s| s.whose) == Some(Whose::Other);
        self.tools.grants.heard(stranger);
        let keeps_language = std::mem::take(&mut self.keeps_language);
        if text.trim().is_empty() {
            return self.settle();
        }
        // Dřív než záznam: tajný údaj do něj nesmí.
        if self.is_form_secret(text) {
            return self.refuse_secret();
        }
        self.tools.next_sentence();
        // „Pošli to podrobněji“ po jiné větě už snímky nemyslí.
        let shared = self.shared_screens.take();
        self.tools.db.record("uživatel", text); // jen česky: druh záznamu
        // Souhlas musí zaznít doopravdy, naučený přeslech z něj ani do něj nic neudělá.
        let chosen = self.chosen(text);
        // Odpověď na výběr dokončuje předchozí větu, její odhady ještě platí.
        if chosen.is_none() {
            self.tools.forget_guesses();
        }
        let number = self.number_said(text);
        let certain = self.waiting.is_some() || chosen.is_some() || number.is_some();
        let fixed = match certain {
            true => None,
            false => crate::misheard::fixed(text, &self.tools.learned.slips()),
        };
        let text = fixed.as_deref().unwrap_or(text);
        self.look_back_at = Some(Instant::now() + QUIET);
        self.look_back_by.get_or_insert(Instant::now() + REGULARLY);
        // „Ano“ po „…, opravdu?“ patří hře, ne nabídnutému úkolu.
        let game = self.game_question.take().is_some();
        let expected = self.expects_until.take();
        // Cokoli řečeného během odpočtu vypnutí zastaví.
        if self.tools.cancel_power() {
            return self.finish(&say!("Vypínání je zrušené.", "Shutting down is cancelled."));
        }
        if let Some(said) = number {
            self.start_anew(spoken, started).await;
            self.pause_errand();
            self.correcting = None;
            self.router.count(false);
            self.asked = text.to_string();
            return self.pick_number(said, expected).await;
        }
        self.tools.hide_numbers();
        if let Some((answer, choice, asked)) = chosen {
            self.start_anew(spoken, started).await;
            self.pause_errand();
            return self.choose(answer, choice, asked);
        }
        let completed = self
            .unfinished
            .take()
            .filter(|(sentence, at)| {
                let alarm = crate::reminders::is_alarm(sentence);
                let (known, rest) = when::find(text, Now::local(), alarm);
                let task = [local::ADD_TASK, local::ADD_IMPORTANT_TASK];
                // Na „Jaký úkol mám přidat?“ se odpovídá i bez času, sám čas ale z povelu
                // úkol nedělá. „V pátek zavolat mámě“ po čase začíná infinitivem a povel to
                // není; rozkaz „vrať“ končí na „ť“.
                let fits = if task.contains(&sentence.as_str()) {
                    let first = rest.first().map_or("", String::as_str);
                    let infinitive = first.trim_end_matches(',').ends_with(['t', 'T']);
                    (infinitive || !guard::is_command(text))
                        && !crate::consent::is_refusal(text)
                        && local::find(text, &self.tools).is_none()
                } else {
                    known != when::Found::Nothing
                };
                at.elapsed() < REPLY_WINDOW && fits
            })
            .map(|(sentence, _)| format!("{sentence} {text}"));
        let text = completed.as_deref().unwrap_or(text);
        self.correcting = None;
        // „Neukládej“ po otázce zavírané aplikace patří jí, ne opravám a povelům.
        let reply = match self.waiting {
            Some(_) => None,
            None => self.tools.dialog_reply(text),
        };
        let corrected = match reply {
            Some(_) => None,
            None => self.corrected(text),
        };
        let text = corrected.as_deref().unwrap_or(text);
        let consent = self.errand_asks_consent();
        // Dokončená věta je nový povel, i kdyby v ní bylo „ne“. Otázku zahodí [`make_way`].
        if corrected.is_none()
            && completed.is_none()
            && let Some(answer) = self.waiting.take()
        {
            let yes = is_consent(text) || is_repeated(text, &self.pending);
            if yes && self.firm && !is_firm_consent(text) {
                self.waiting = Some(answer);
                self.speak(&say!(
                    "Na tohle potřebuji slovo souhlasím.",
                    "For this I need the words “I agree”."
                ));
                self.hud.set(
                    State::Confirm,
                    &say!("řekněte „souhlasím“", "say “I agree”"),
                );
                return;
            }
            // „Zruš povolení“ není odpověď. Otázka propadne a věta se splní níž.
            if yes || crate::consent::is_refusal(text) && crate::consent::wish(text).is_none() {
                self.games.forget_question();
                let about = std::mem::take(&mut self.about);
                let lasting = yes && is_lasting(text);
                let allowed = match yes {
                    // Jde jen do ukazatele a záznamu, ty jsou česky.
                    true => reply::within(Lang::Cs, || self.tools.grants.allow(&about, lasting)),
                    false => Vec::new(),
                };
                // Výčet povoleného je česky pro záznam, anglická věta ho proto neopakuje.
                let list = allowed.join("; ");
                self.hud.set(
                    State::Working,
                    &match yes {
                        true if lasting && allowed.is_empty() => say!(
                            "Provádím, na tohle se ale zeptám pokaždé",
                            "Doing it, but I will ask about this every time"
                        ),
                        // jiné údaje: výčet je česky pro záznam
                        true if lasting => say!(
                            "Provádím a neptám se: {list}",
                            "Doing it, and I will not ask again"
                        ),
                        true => say!("Provádím", "Doing it"),
                        false => say!("Dobře, nechám to být", "Okay, I will leave it"),
                    },
                );
                for what in &allowed {
                    self.tools
                        .db
                        .record("souhlas", &format!("smím i příště: {what}")); // jen česky: záznam
                }
                self.agreed = (yes && !lasting).then(|| (about, Instant::now()));
                let what = if yes { "povoleno" } else { "nepovoleno" };
                let record = format!("{what}: {}", self.question);
                self.tools.db.record("souhlas", &record);
                let _ = answer.send(yes);
                return;
            }
            // Jiná věta není souhlas, bere se jako nový požadavek.
        }
        if is_afterthought(text)
            && matches!(spoken.and_then(|s| s.whose), None | Some(Whose::Owner))
            && let Some((about, at)) = self.agreed.take()
            && at.elapsed() < REPLY_WINDOW
        {
            let allowed = self.tools.grants.allow(&about, true);
            return self.finish(&match allowed.is_empty() {
                true => say!(
                    "Na tohle se zeptám pokaždé.",
                    "I will ask about this every time."
                ),
                false => say!(
                    "Dobře, nebudu se ptát, když budu: {}.",
                    "Okay, I will not ask when I: {}.",
                    allowed.join("; ")
                ),
            });
        }
        // Za čekající otázkou: „souhlasím“ patří jí.
        if self
            .form_hears(text, reply.is_some(), spoken, started)
            .await
        {
            return;
        }
        self.start_anew(spoken, started).await;
        if self
            .errand_hears(text, reply.is_some(), game, consent)
            .await
        {
            return;
        }

        // Řeč odpovědi mění jen nová žádost. Souhlas, číslo, výběr, doplněný čas, tlačítko ani
        // odpověď na otázku ji nemění a rutina ji má ze záznamu.
        let answers_game = game
            && (is_consent(text)
                || crate::engine::is_confirmation(text)
                || crate::consent::is_refusal(text));
        if completed.is_none() && reply.is_none() && !keeps_language && !answers_game {
            reply::set(reply::language(text));
        }

        if let Some(reply) = reply {
            self.asked = text.to_string();
            return self.perform(Local::Do(Action::AnswerDialog(reply))).await;
        }
        let text = guard::after_no(text).unwrap_or(text);
        if self.picture_to_phone(text)
            || self.screens_to_phone(text, shared)
            || self.open_on_phone(text)
            || self.stops_aside(text)
            || self.tells_works(text)
        {
            return;
        }
        let lesson = learned::lesson(text).is_some();
        self.note_claude();
        // Práci po krocích nesmí vzít naučený povel ani pravidla.
        let planned = decide::wants_plan(&self.tools, text);
        // O grafu a diagramu se rozhodne dřív než naučený povel a pravidla.
        let last = self.last_talk();
        let figure = figures::takes(&self.tools, text, &last)
            || figures::wants_diagram(&self.tools, text, &last);
        let own = match figure {
            true => None,
            false => self.tools.learned.own(text),
        };
        let local = match own {
            _ if planned || figure => None,
            Some(actions) => Some(Local::All(actions)),
            // V „když řeknu…, otevři…“ se nic otevírat nemá.
            None if lesson => None,
            // „Co se tam děje“ z telefonu myslí počítač.
            None if self.phone.is_some() && crate::doing::wanted(text, true) => Some(Local::Doing),
            None => local::find(text, &self.tools),
        };
        if self.alarms_on_phone(text, local.as_ref()) {
            return;
        }
        // Čemu se na obrazovce nic nepodobá, to najde podle smyslu místní model.
        let local = match local {
            Some(Local::Do(click @ Action::Click(Target::Named(_))))
                if self.router.is_enabled() =>
            {
                let (tools, wanted) = (Arc::clone(&self.tools), click.clone());
                let found = crate::reply::spawn_blocking(move || tools.resolve(&wanted)).await;
                (!matches!(found, Ok(Resolved::Nothing))).then_some(Local::Do(click))
            }
            local => local,
        };
        // „Připomeň mi to“ má otázku navíc, jen když rozhovor neřekne, o co jde.
        let follows = learned::refers_back(text) && self.router.is_enabled();
        let fresh = !self.history.is_empty() && self.last_exchange.elapsed() < FORGET_HISTORY;
        let (local, fallback) = match local {
            Some(Local::AskWhen { .. } | Local::Offer { .. } | Local::Form { .. })
                if follows && fresh =>
            {
                (None, local)
            }
            local => (local, None),
        };
        self.tools.notice_app(text);
        let (games, heard, known) = (self.games.clone(), text.to_string(), local.is_some());
        let game = crate::reply::spawn_blocking(move || games.command(&heard, known)).await;
        match game {
            Ok(Some(reply)) => return self.play(reply),
            Ok(None) => {}
            Err(_) => return self.fail(INTERNAL.now()),
        }

        let reply_to_claude = self
            .claude_asked
            .take()
            .is_some_and(|at| at.elapsed() < REPLY_WINDOW);
        // „Zeptej se Clauda“ platí pro předchozí otázku, „zeptej se Clauda na…“ pro tuhle.
        let (text, forced) = match (&local, guard::for_claude(text)) {
            (Some(Local::AskClaude), _) => match self.history.last() {
                Some(last) => {
                    let question = last.question.clone();
                    self.doubt(&question);
                    (question, true)
                }
                None => {
                    return self.finish(&say!("Na co se ho mám zeptat?", "What should I ask him?"));
                }
            },
            (Some(_), _) => (text.to_string(), false),
            (None, Some(question)) => (question, true),
            (None, None) => (text.to_string(), false),
        };
        if let Some(local) = local
            && !forced
        {
            self.router.count(false);
            self.asked = text;
            return self.perform(local).await;
        }
        self.let_go();

        self.hud.source(reply::Text::default());
        self.hud.set(State::Working, &format!("„{text}“"));
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        self.asked = text.clone();
        self.acted = false;
        let recall = !forced && !reply_to_claude && db::is_recall(&text);
        let talk = self.talk(&text);
        let untold: Vec<_> = self
            .history
            .iter()
            .filter(|e| !e.told_claude && !e.private)
            .map(|e| (e.question.clone(), e.answer.clone()))
            .collect();
        let untold_earlier = match self.earlier.told_claude {
            true => String::new(),
            false => self.earlier.text(),
        };
        let (router, tools, brain, queue) = (
            self.router.clone(),
            Arc::clone(&self.tools),
            self.brain.clone(),
            self.queue.clone(),
        );
        let game = self.games.playing();
        let diagram = figures::wants_diagram(&self.tools, &text, &self.last_talk());
        let over_limit = self.spending.is_over(self.store.get().limit_mesicne);
        self.turn = Some(crate::reply::spawn(async move {
            let mut meant = None;
            if !forced
                && !planned
                && let Some(done) = figures::on_figure(&tools, &text, &talk, None, &events).await
            {
                for event in done {
                    let _ = events.send(event);
                }
                return Ok(());
            }
            let why = if forced {
                // Programování jde na předplatné, i když si uživatel o Clauda řekne.
                if let Some(done) = decide::for_claude_code(&tools, &text, &talk, &events).await {
                    let _ = events.send(done);
                    return Ok(());
                }
                "přál jste si to" // jen česky: důvod předání Claudovi
            } else if reply_to_claude && !lesson && !guard::is_command(&text) {
                "odpověď na jeho otázku" // jen česky: důvod předání Claudovi
            } else {
                let outcome = if planned {
                    Err("úkol na více kroků") // jen česky: důvod předání Claudovi
                } else if recall {
                    let meant = decide::recollected(&router, &tools, &text, &events).await;
                    let (tools, question) = (Arc::clone(&tools), text.clone());
                    let found = crate::reply::spawn_blocking(move || {
                        tools.db.recall_with(&question, Now::local(), meant)
                    });
                    match found.await {
                        Ok(Ok(Some(answer))) => {
                            let _ = events.send(Event::Local(Local::Say(answer)));
                            return Ok(());
                        }
                        Ok(Ok(None)) => {}
                        Ok(Err(e)) => crate::problem!("{e:#}"),
                        Err(e) => crate::problem!("{e}"),
                    }
                    // Místní model by si minulost vymyslel.
                    Err("potřebuje projít záznam") // jen česky: důvod předání Claudovi
                } else if diagram {
                    Err("diagram popíše Claude") // jen česky: důvod předání Claudovi
                } else if let Some(done) =
                    decide::on_drawn(&router, &tools, &text, &talk, &events).await
                {
                    Ok(done)
                } else {
                    if decide::may_follow(&text, &talk) {
                        meant = router.complete_sentence(&text, &talk).await;
                    }
                    if let Some(full) = &meant {
                        crate::note!("Rozumím tomu jako: {full}"; "I understand it as: {full}");
                        decide::learn_slip(&tools, &talk, &text, full);
                        let _ = events.send(Event::Understood(full.clone()));
                    }
                    // Doplněná věta o grafu nebo diagramu patří jim dřív než pravidlům.
                    let ruled = match &meant {
                        Some(full)
                            if figures::takes(&tools, full, &talk)
                                || figures::wants_diagram(&tools, full, &talk) =>
                        {
                            None
                        }
                        Some(full) => decide::by_rules(full, &tools),
                        None => fallback,
                    };
                    match ruled {
                        Some(local) => Ok(vec![Event::Local(local)]),
                        None => {
                            let whole = meant.as_deref().unwrap_or(&text);
                            decide(&router, &tools, whole, &talk, &events).await
                        }
                    }
                };
                match outcome {
                    // Na Claudovu otázku smí místně jen jasný povel, ne odpověď.
                    Ok(done) if reply_to_claude && !matches!(done[..], [Event::Local(_), ..]) => {
                        "odpověď na jeho otázku" // jen česky: důvod předání Claudovi
                    }
                    Ok(done) => {
                        for event in done {
                            let _ = events.send(event);
                        }
                        return Ok(());
                    }
                    Err(why) => why,
                }
            };
            crate::note!("Předávám Claudovi: {why}"; "Handing over to Claude: {why}");
            tools.db.record(db::HANDOFF, &format!("{why}: {text}"));
            let refusal = match brain {
                Some(_) if over_limit => Event::Refused {
                    shown: crate::reply::Text(
                        "měsíční limit útraty je vyčerpaný",
                        "the monthly spending limit is used up",
                    )
                    .now(),
                    spoken: crate::reply::Text(
                        "Měsíční limit na Claude je vyčerpaný. Místní povely fungují dál.",
                        "The monthly limit for Claude is used up. Local commands still work.",
                    )
                    .now(),
                },
                Some(brain) => {
                    let _ = events.send(Event::AskingClaude(why));
                    let mut brain = queue.lock(&brain).await;
                    brain.game = game;
                    brain.missed = untold;
                    brain.earlier = untold_earlier;
                    brain.meant = meant;
                    // O diagramu může rozhodnout až doplněná věta.
                    brain.diagram = diagram || why == "diagram popíše Claude"; // jen česky: důvod předání Claudovi
                    return brain.ask(&text, &events).await;
                }
                None => Event::Refused {
                    shown: crate::reply::Text(
                        "na tohle potřebuji Claude",
                        "I need Claude for this",
                    )
                    .now(),
                    spoken: crate::reply::Text(
                        "Na to potřebuji připojení ke Claudovi.",
                        "I need a connection to Claude for that.",
                    )
                    .now(),
                },
            };
            let _ = events.send(refusal);
            Ok(())
        }));
    }

    /// Zapíše pro [`decide`], jestli je teď Claude k dispozici.
    fn note_claude(&self) {
        let limit = self.store.get().limit_mesicne;
        let off = self.brain.is_none() || self.spending.is_over(limit);
        self.tools.no_claude.store(off, Ordering::Relaxed);
    }

    /// Výběr štítku, dokud jsou čísla vidět.
    pub(super) fn number_said(&self, text: &str) -> Option<numbers::Said> {
        let shown = self.tools.numbers_shown();
        shown.then(|| numbers::said(text)).flatten()
    }

    /// Provede, co uživatel vybral číslem. `expected`: dokdy se na číslo čekalo.
    async fn pick_number(&mut self, said: numbers::Said, expected: Option<Instant>) {
        let target = |end| match end {
            End::Number(n) => Target::Shown(n),
            End::Name(name) => Target::Named(name),
        };
        let action = match said {
            numbers::Said::Click(n) => Action::Click(Target::Shown(n)),
            numbers::Said::RightClick(n) => Action::RightClick(Some(Target::Shown(n))),
            numbers::Said::Drag(from, to) => Action::Drag {
                from: target(from),
                to: target(to),
            },
            numbers::Said::Hide => Action::HideNumbers,
        };
        let targets = match &action {
            Action::Click(target) | Action::RightClick(Some(target)) => vec![target],
            Action::Drag { from, to } => vec![from, to],
            _ => Vec::new(),
        };
        let missing = targets.into_iter().find_map(|target| match target {
            Target::Shown(n) if !self.tools.has_number(*n) => Some(*n),
            _ => None,
        });
        if let Some(n) = missing {
            self.expects_until = expected;
            return self.finish(&say!("Číslo {n} tu není.", "There is no number {n} here."));
        }
        // Před kliknutím i před otázkou, okno má být vidět celé.
        self.tools.hide_numbers();
        self.perform(Local::Do(action)).await;
    }

    /// Uvolní místo nové větě.
    pub(super) async fn start_anew(&mut self, spoken: Option<Spoken>, started: Instant) {
        self.make_way().await;
        self.said.clear();
        self.asked.clear();
        self.by_claude = false;
        self.by_claude_code = false;
        self.pictured = false;
        self.router.forget_use();
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        self.running = Some(Running::new(spoken, started));
    }

    /// Jen poslední výměna, podle ní se pozná věta o právě ukázaném grafu.
    pub(super) fn last_talk(&self) -> Talk {
        let last = self.history.last();
        let pair = last.map(|e| (e.question.clone(), e.answer.clone()));
        Talk {
            history: pair.into_iter().collect(),
            pictured: last.is_some_and(|e| e.pictured),
            ..Talk::default()
        }
    }

    /// Co má místní model o větě a rozhovoru vědět.
    fn talk(&self, text: &str) -> Talk {
        let coding = &self.history[self.history.len().saturating_sub(2)..];
        Talk {
            shows_pictures: self.phone.as_ref().is_some_and(Line::shows_pictures),
            history: self
                .history
                .iter()
                .map(|e| {
                    let answer = if e.private { PRIVATE_ANSWER } else { &e.answer };
                    (e.question.clone(), answer.into())
                })
                .collect(),
            pictured: self.history.last().is_some_and(|e| e.pictured),
            earlier: self.earlier.text(),
            coding: coding
                .iter()
                .map(|e| (e.question.clone(), e.answer.clone()))
                .collect(),
            private: coding.iter().any(|e| e.private),
            facts: self.tools.memory.relevant(text).unwrap_or_else(|e| {
                crate::problem!("paměť: {e:#}"; "memory: {e:#}");
                Vec::new()
            }),
            examples: self.tools.learned.similar(text),
            // Navázat na minulé dny se hodí jen na začátku povídání.
            topics: if self.history.is_empty() && guard::is_small_talk(text) {
                self.tools.db.topics().unwrap_or_default()
            } else {
                Vec::new()
            },
            known: self.tools.knowledge.related(text).unwrap_or_default(),
        }
    }

    /// Uživatel možná ještě nedomluvil. Místní model o větě zatím aspoň rozhodne, aby se pak
    /// nečekalo. Nic se neprovádí ani nezapisuje.
    pub(super) fn think_ahead(&mut self, text: &str) {
        let answers = self.waiting.is_some()
            || self.game_question.is_some()
            || self.is_choosing()
            || self
                .claude_asked
                .is_some_and(|at| at.elapsed() < REPLY_WINDOW)
            || self
                .unfinished
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() < REPLY_WINDOW)
            || self.cut_short.is_some();
        // Dokud Luna něco vyřizuje, patří model jí.
        if answers || self.is_dictating() || self.turn.is_some() {
            return;
        }
        // Model skládá odpověď už teď, v řeči, kterou pak nastaví `hear`.
        let lang = reply::language(text);
        let text = guard::after_no(text).unwrap_or(text);
        let last = self.last_talk();
        if figures::takes(&self.tools, text, &last)
            || figures::wants_diagram(&self.tools, text, &last)
            || self.tools.learned.own(text).is_some()
            || local::find(text, &self.tools).is_some()
            || self.phone.is_some() && crate::doing::wanted(text, true)
            || crate::on_phone::clock(text, false, Now::local()).is_some()
            || db::is_recall(text)
        {
            return self.router.forget_ahead();
        }
        self.let_go();
        let talk = self.talk(text);
        if decide::may_follow(text, &talk) {
            return reply::within(lang, || self.router.complete_ahead(text, talk));
        }
        self.note_claude();
        if !decide::is_for_model(&self.tools, text) {
            return self.router.forget_ahead();
        }
        // `decide` se ptá na stejnou podobu věty.
        reply::within(lang, || {
            self.router
                .think_ahead(&crate::mixed::for_model(text), talk);
        });
    }

    /// Ukáže výsledek herního povelu. Povedený stisk je vidět ve hře, tak o něm nemluví.
    pub(super) fn play(&mut self, reply: Reply) {
        self.hud.source(crate::games::GAME);
        match reply {
            Reply::Pressed(name) => {
                crate::note!("Hra: {name}"; "Game: {name}");
                self.tools.undo.begin();
                self.tools.undo.push(Step::Never(crate::reply::Text(
                    "co se stalo ve hře, vrátíte jen tam",
                    "what happened in the game can be taken back only there",
                )));
                self.tools.db.record("hra", &name);
                self.hud.set(State::Done, &name);
            }
            Reply::AlreadySet(text) => self.finish(&text),
            Reply::Confirm(name) => {
                self.ask(
                    &say!("{name}, opravdu?", "{name}, really?"),
                    None,
                    false,
                    false,
                );
                self.hud.set(State::Confirm, &name);
                self.game_question = Some((name, Instant::now() + Reply::CONFIRM_WINDOW));
            }
            Reply::Cancelled => {
                self.finish(&say!("Dobře, nechám to být.", "Okay, I will leave it."));
            }
            Reply::Unsure(options) => {
                self.fail(&say!(
                    "Nevím jistě: {options}?",
                    "I am not sure: {options}?"
                ));
                self.speak(&say!(
                    "Nevím jistě. {options}?",
                    "I am not sure. {options}?"
                ));
            }
            Reply::Failed(problem) => {
                self.fail(&problem);
                self.speak(&problem);
            }
        }
    }

    /// Vyřídí větu na tomto počítači.
    pub(super) async fn perform(&mut self, local: Local) {
        self.hud.source(LOCALLY);
        match local {
            Local::Silence if self.is_dictating() => self.end_dictation(),
            Local::Silence => self.hud.set(State::Idle, ""),
            Local::AskClaude => {}
            Local::ToClaudeApp(text) => self.hand_to_claude(text),
            Local::InClaudeCode(work) => self.in_claude_code(&work),
            Local::NewConversation => self.new_conversation().await,
            Local::PairPhone => self.pair_phone(),
            Local::Routine(request) => {
                let (routines, now) = (&self.tools.routines, Now::local());
                let before = routines.all();
                let done = match request {
                    routines::Request::Add(_) if self.tools.db.is_anonymous() => {
                        return self.finish(NOT_SAVED.now());
                    }
                    routines::Request::Add(plan) => routines.add(plan, now),
                    routines::Request::Cancel(which) => routines.cancel(&which, now),
                    routines::Request::CancelAll => routines.cancel_all(),
                    routines::Request::Speak => {
                        let kind = crate::wording::Kind::Routine;
                        self.tools.note_listed(kind, &self.tools.items(kind, now));
                        Ok(routines.spoken(now))
                    }
                };
                if let Some(change) = Change::between(&before, &routines.all()) {
                    self.tools.undo.begin();
                    self.tools.undo.push(Step::Routines(change));
                }
                match done {
                    Ok(said) => self.finish(&said),
                    Err(e) => self.finish(&say!("Nejde to: {e:#}.", "That does not work: {e:#}.")),
                }
            }
            Local::LookBack => self.look_back_now(),
            Local::CheckUp => self.check_up(),
            Local::Week => self.week(),
            Local::Doing => self.doing(),
            Local::Permissions(wish) => {
                let said = self.tools.grants.answer(&wish);
                self.finish(&said);
            }
            Local::Dictate { app, text } => {
                self.start_dictation(app).await;
                if let Some(text) = text.filter(|_| self.is_dictating()) {
                    self.dictate(&text).await;
                }
            }
            Local::EndDictation => self.end_dictation(),
            Local::Anonymous(on) => self.anonymous(on).await,
            Local::Spending => {
                let spent = self.spending.sentence(self.store.get().limit_mesicne);
                self.finish(&spent);
            }
            Local::Say(answer) => self.finish(&answer),
            Local::Events { said, items } => {
                self.tools.note_listed(crate::wording::Kind::Event, &items);
                let note = "(přečetla jsem kalendář)".to_string(); // jen česky: poznámka do záznamu
                self.tools.db.record("Luna", &note);
                self.announce_as(&said, note);
            }
            Local::Private {
                said,
                note,
                content,
            } => {
                self.tools.db.record("Luna", &note);
                self.announce_read(&said, note, content);
            }
            // „Přidej to do kalendáře“, které rozhovor nedoplnil: chybí název i čas.
            Local::AskWhen { question, sentence }
                if question == local::agenda::WHAT.now() && !has_time(&sentence) =>
            {
                let form = Local::form(local::About::Event, question, sentence);
                Box::pin(self.perform(form)).await
            }
            Local::AskWhen { question, sentence } => self.ask_when(question, sentence),
            Local::Form {
                form,
                about,
                question,
                sentence,
            } => self.start_form(form, about, question, sentence),
            Local::Offer { said, offer } => {
                // Nabídka po přehledu přichází bez vlastní věty.
                if !said.is_empty() {
                    self.finish(&said);
                }
                self.offer(offer);
            }
            Local::Teach { .. } if self.store.is_anonymous() => self.finish(NOT_SAVED.now()),
            Local::Teach { phrase, actions } => {
                let named = format!("„{phrase}“");
                let done = self.tools.learned.teach(&phrase, actions);
                let said = match done {
                    Ok(true) => {
                        self.tools.undo.begin();
                        self.tools.undo.push(Step::Command(phrase));
                        say!(
                            "Dobře, povel {named} si pamatuji.",
                            "Okay, I will remember the command {named}."
                        )
                    }
                    Ok(false) => say!(
                        "{named} jako povel použít nejde.",
                        "{named} cannot be used as a command."
                    ),
                    Err(e) => return self.fail(&format!("{e:#}")),
                };
                self.finish(&said);
            }
            Local::Do(action) => self.act(vec![action]),
            Local::All(actions) => self.act(actions),
        }
    }

    /// Zeptá se na čas. Odpověď se připojí za `sentence`.
    pub(super) fn ask_when(&mut self, question: &str, sentence: String) {
        self.unfinished = Some((sentence, Instant::now()));
        self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
        // Podle otazníku se poslouchá i po domluvení.
        self.said = question.into();
        self.finish(question);
    }

    /// Zeptá se, jestli má udělat i něco navíc. Bez „ano“ se nestane nic.
    pub(super) fn offer(&mut self, offer: Offer) {
        let Offer {
            question,
            yes,
            unfinished,
        } = offer;
        self.unfinished = unfinished.map(|sentence| (sentence, Instant::now()));
        self.said.clear();
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.turn = Some(crate::reply::spawn(async move {
            let (answer, reply) = oneshot::channel();
            let _ = events.send(Event::Confirm {
                shown: question.clone(),
                note: question.clone(),
                question,
                detail: None,
                firm: false,
                // Příště se nabídne zas.
                about: Vec::new(),
                answer,
            });
            if tokio::time::timeout(CONFIRM_TIMEOUT, reply).await == Ok(Ok(true)) {
                let _ = events.send(Event::Local(Local::All(yes)));
            }
            Ok(())
        }));
    }

    /// „Týdenní souhrn“: čísla spočítá program, témata shrne místní model.
    fn week(&mut self) {
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        let label = say!("Týdenní souhrn", "Weekly summary");
        self.hud.set(State::Working, &label);
        self.chore = Some(Work::new(Chore::Week, &label));
        let (tools, router) = (Arc::clone(&self.tools), self.router.clone());
        let (spending, store) = (self.spending.clone(), self.store.clone());
        self.turn = Some(crate::reply::spawn(async move {
            let counted = crate::reply::spawn_blocking(move || {
                let now = Now::local();
                let week = week::summary(&tools.db, &spending, &store, now)?;
                anyhow::Ok(week.map(|mut week| {
                    week.said += &week::planned(&tools, now);
                    week
                }))
            });
            let said = match counted.await?? {
                None => say!(
                    "Za poslední týden v záznamu nic nemám.",
                    "I have nothing on record for the past week."
                ),
                Some(week) => match router.themes(&week.sentences).await {
                    Some(themes) => format!("{} {themes}", week.said),
                    None => week.said,
                },
            };
            // O čem se mluvilo, se s další otázkou ke Claudovi dostat nemá.
            let note = "(řekla jsem týdenní souhrn)".into(); // jen česky: poznámka do záznamu
            let _ = events.send(Event::Local(Local::Private {
                said,
                note,
                content: false,
            }));
            Ok(())
        }));
    }

    /// „Co se děje na počítači“: programy a zátěž zazní hned, obrazovky popíše místní model.
    fn doing(&mut self) {
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        self.hud.set(
            State::Working,
            &say!("Dívám se, co se děje", "Looking at what is going on"),
        );
        let luna = self.own_work();
        let (tools, router) = (Arc::clone(&self.tools), self.router.clone());
        let asked = self.asked.clone();
        let offer = self.store.get().telefon_snimky
            && self.phone.as_ref().is_some_and(Line::shows_pictures);
        self.turn = Some(crate::reply::spawn(async move {
            decide::on_doing(&router, &tools, &asked, luna, offer, &events).await
        }));
    }

    /// „Ne, myslel jsem Discord“ převede na celý povel a zapamatuje si, co se opravuje.
    pub(super) fn corrected(&mut self, text: &str) -> Option<String> {
        let meant = learned::correction(text)?;
        let asked = if self.asked.is_empty() {
            let last = self.history.last()?;
            if self.last_exchange.elapsed() > REPLY_WINDOW {
                return None;
            }
            last.question.clone()
        } else {
            self.asked.clone()
        };
        let command = if guard::is_command(&meant) {
            meant
        } else if local::said_app(&asked).is_none() && self.router.is_enabled() {
            // Kam oprava patří, pozná model podle celého rozhovoru.
            return None;
        } else {
            // Stejné sloveso, jen jiná aplikace. Špatně slyšené jméno se stane přezdívkou.
            let verb = asked.split_whitespace().find(|w| guard::is_command(w))?;
            if let Some(said) = local::said_app(&asked)
                && self.tools.find_app(&said).is_err()
                && let Ok(app) = self.tools.find_app(&meant)
                && let Err(e) = self.tools.learned.nickname(&said, &app.name)
            {
                crate::problem!("{e:#}");
            }
            format!("{verb} {meant}")
        };
        self.correcting = Some(asked);
        Some(command)
    }

    /// Místní odpověď uživatele nepřesvědčila, příště ji dá rovnou Claude.
    pub(super) fn doubt(&self, question: &str) {
        if self.store.is_anonymous() {
            return;
        }
        let forgotten = self.tools.knowledge.forget(question);
        if self.store.get().uceni
            && let Err(e) = forgotten.and_then(|_| self.tools.learned.doubt(question))
        {
            crate::problem!("{e:#}");
        }
    }

    pub(super) fn act(&mut self, actions: Vec<Action>) {
        // Telefon zná jen rozhovor, `Tools::run` snímky poslat neumí.
        if let [Action::SendScreens { which, halves }] = actions[..] {
            return self.send_screens(which, halves);
        }
        self.act_on(actions, Vec::new());
    }

    /// Provede akce, na rizikové se nejdřív jednou zeptá. Běží vedle hlavní smyčky, takže
    /// ani pomalý internet nebo zamrzlé okno nezdrží klávesu, časovač a „ticho“.
    ///
    /// `guesses`: jména, která už uživatel vybral, a u které akce.
    pub(super) fn act_on(&mut self, actions: Vec<Action>, guesses: Vec<(usize, Guess)>) {
        let lesson = self.correcting.take();
        self.tools.forget_offer();
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        let tools = Arc::clone(&self.tools);
        let no_numbers = match self.phone.is_some() {
            _ if !actions.contains(&Action::ShowNumbers) => None,
            true => Some(
                crate::reply::Text(
                    "Čísla ukážu jen u počítače.",
                    "I only show numbers at the computer.",
                )
                .now(),
            ),
            false => self.games.playing().map(|_| {
                crate::reply::Text(
                    "Ve hře čísla neukazuji.",
                    "I do not show numbers in a game.",
                )
                .now()
            }),
        };
        self.turn = Some(crate::reply::spawn(async move {
            let judge = Arc::clone(&tools);
            let judged = crate::reply::spawn_blocking(move || {
                let (actions, guesses) = judge.settle(actions, guesses)?;
                let rule = |(at, action): (usize, &Action)| {
                    // Dřívější souhlas platil věci, kterou uživatel jmenoval, ne odhadu.
                    match guesses.iter().any(|(i, _)| *i == at) {
                        true => (judge.guess_rule(action), Scope::default()),
                        false => judge.permitted(action, false),
                    }
                };
                let rules: Vec<_> = actions.iter().enumerate().map(rule).collect();
                Ok((actions, guesses, rules))
            })
            .await?;
            let (actions, guesses, rules) = match judged {
                Ok(judged) => judged,
                Err(choice) => {
                    let _ = events.send(Event::Which(choice));
                    return Ok(());
                }
            };
            // Odhad by se s opravenou větou naučil jako jistota.
            if let Some(asked) = lesson.filter(|_| guesses.is_empty())
                && !learned::refers_back(&asked)
                && let Ok(true) = tools.learned.teach(&asked, actions.clone())
            {
                crate::note!("Naučila jsem se: {asked}"; "I have learned: {asked}");
            }
            let firm = rules.iter().any(|(r, _)| matches!(r, Rule::Firm(_)));
            let mut about = Vec::new();
            let (mut questions, mut notes) = (Vec::new(), Vec::new());
            let mut confirmed = Vec::new();
            for (at, (action, (rule, scope))) in actions.iter().zip(rules).enumerate() {
                if let Rule::Ask(question) | Rule::Firm(question) = rule {
                    notes.push(action.consent_note(&question));
                    questions.push(question);
                    about.push(scope);
                    let named = guesses.iter().filter(|(i, _)| *i == at);
                    confirmed.extend(named.map(|(_, guess)| guess));
                }
            }
            if !questions.is_empty() {
                let question = questions.join(" ");
                let commands: Vec<_> = actions.iter().filter_map(Action::command).collect();
                let detail = (!commands.is_empty()).then(|| commands.join("\n"));
                let (answer, reply) = oneshot::channel();
                let _ = events.send(Event::Confirm {
                    shown: question.clone(),
                    note: notes.join(" "),
                    question,
                    detail,
                    firm,
                    about,
                    answer,
                });
                // Rizikovou akci provede, jen když uživatel po upozornění souhlasí.
                if !matches!(
                    tokio::time::timeout(CONFIRM_TIMEOUT, reply).await,
                    Ok(Ok(true))
                ) {
                    return Ok(());
                }
                for guess in confirmed {
                    tools.learn_name(guess);
                }
            }
            let private = actions.iter().any(|a| tools.is_private(a));
            let content = actions
                .iter()
                .any(|a| matches!(a, Action::ReadAloud | Action::SpeakNotes));
            // Zrušená úloha zahodí jen čekání, vlákno s akcemi se musí zastavit samo.
            let stop = StopOnDrop::default();
            let stopped = Arc::clone(&stop.0);
            let done = crate::reply::spawn_blocking(move || {
                let mut said = Vec::new();
                if actions != [Action::Undo] {
                    tools.undo.begin();
                }
                let mut windows = Windows::default();
                for (i, action) in actions.iter().enumerate() {
                    let ready = windows.await_for(action, &tools, &stopped);
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    let since = Instant::now();
                    let run = || match no_numbers {
                        Some(why) if *action == Action::ShowNumbers => Ok(why.into()),
                        _ => tools.run(action),
                    };
                    match ready.and_then(|()| run()) {
                        Ok(answer) => said.push(answer),
                        // Další akce by mohly na nepovedené stavět.
                        Err(e) => {
                            let said = said.join(" ");
                            let told = told(&said, i, actions.len(), &e);
                            return (said, Some(format!("{e:#}")), told);
                        }
                    }
                    windows.notice(action, since, &tools);
                }
                (said.join(" "), None, None)
            });
            let (said, problem, told) = done.await?;
            let _ = events.send(Event::Finished(brain::Outcome {
                said,
                problem,
                told,
                private,
                content,
            }));
            Ok(())
        }));
    }

    /// Kód patří na obrazovku, nahlas zazní jen začátek.
    pub(super) fn developed(&mut self, text: &str, said: &str, from: Option<String>) {
        println!("Luna: {text}");
        self.feed.reply(text, false, false);
        match &self.phone {
            Some(phone) => phone.reply_reading(text, said, &self.model_shown(), false),
            None => self.speak_model(said),
        }
        let db = &self.tools.db;
        match &from {
            Some(from) => db.record("Luna", &format!("(radila jsem s kódem: {from})")), // jen česky: poznámka do záznamu
            None => db.record_shown(Now::local().stamp(), "Luna", text, Some(text)),
        }
        self.hud.set(State::Done, said);
        self.remember(text.into(), false);
        if let Some(last) = self.history.last_mut() {
            last.private = from.is_some();
        }
    }

    /// Rozhovor předá do aplikace Claude rozepsaný, odešle ho uživatel sám.
    fn hand_to_claude(&mut self, text: Option<String>) {
        let last = self.history.last();
        let text = text.or_else(|| last.map(|e| prompt_about(&e.question, &e.answer)));
        let Some(text) = text else {
            return self.finish(&say!(
                "Zatím nemám co předat.",
                "I have nothing to hand over yet."
            ));
        };
        match crate::desktop::open(&self.tools, &text) {
            Ok(said) => self.finish(&said),
            Err(e) => {
                self.fail(&format!("{e:#}"));
                self.speak(&say!(
                    "Claude Desktop se nepodařilo otevřít.",
                    "I could not open Claude Desktop."
                ));
            }
        }
    }

    /// Dá práci Claude Code do jeho okna. Otevření nic nemění, úpravy schvaluje uživatel tam.
    fn in_claude_code(&mut self, work: &crate::claude_code::Work) {
        let task = match self.history.last() {
            Some(last) if work.on_last => prompt_about(&last.question, &last.answer) + DO_IT_HERE,
            None if work.on_last => {
                return self.finish(&say!(
                    "Zatím nemám co předat.",
                    "I have nothing to hand over yet."
                ));
            }
            _ => work.task.clone(),
        };
        match self.tools.claude_code.open(&self.tools, work, &task) {
            Ok(said) => self.finish(&said),
            Err(e) => {
                self.fail(&format!("{e:#}"));
                self.speak(&say!(
                    "Claude Code se nepodařilo otevřít: {e:#}.",
                    "I could not open Claude Code: {e:#}."
                ));
            }
        }
    }

    /// Oznámí výsledek akcí. Zápis udělaly už nástroje.
    pub(super) fn report(&mut self, done: brain::Outcome) {
        if self.tools.numbers_shown() {
            self.expects_until = Some(Instant::now() + NUMBERS_FOR);
        }
        match done.problem {
            // Obsah okna uživatel Claudovi ukázat nedovolil.
            None if done.private => {
                let note = "(pracovala jsem v okně uživatele)".into(); // jen česky: poznámka do záznamu
                self.announce_read(&done.said, note, done.content);
            }
            None => {
                self.announce_read(&done.said, done.said.clone(), done.content);
                let offer = self.tools.offer.lock().unwrap().take();
                if let Some(offer) = offer {
                    self.offer(offer);
                }
            }
            Some(problem) => {
                self.fail(&problem);
                match done.told {
                    Some(told) => self.say(&told),
                    None => self.speak(&say!(
                        "{} To se bohužel nepovedlo.",
                        "{} Unfortunately that did not work.",
                        done.said
                    )),
                }
            }
        }
    }
}

fn has_time(sentence: &str) -> bool {
    let timing = crate::agenda::timing(sentence, Now::local()).0;
    matches!(timing, crate::agenda::Timing::At(_))
}

/// Zastaví zbylé akce, když úloha, která na ně čeká, skončí.
#[derive(Default)]
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Okna, která otevřela nebo dala dopředu táž věta. Další povel na ně musí počkat, jinak by
/// sáhl do předchozího okna.
#[derive(Default)]
struct Windows {
    known: Vec<String>,
    /// Okno, které má být vepředu. `None`, když ho věta umístila, zavřela nebo neměnila.
    front: Option<String>,
    /// Aplikace, které se při zavírání v téhle větě na něco zeptaly.
    asking: Vec<String>,
    /// Ta z nich, jejíž otázka je teď vepředu. Klávesa nebo text by jí odpověděly.
    question: Option<String>,
}

impl Windows {
    fn name(app: &str, tools: &Tools) -> String {
        tools.closable(app).unwrap_or_else(|| app.into())
    }

    fn await_for(&self, action: &Action, tools: &Tools, stopped: &AtomicBool) -> Result<()> {
        let in_front = action.is_on_screen() || matches!(action, Action::Window { app: None, .. });
        if let Some(app) = self.question.as_ref().filter(|_| in_front) {
            anyhow::bail!(say!(
                "vepředu je otázka aplikace {app}",
                "a question from {app} is in front"
            ));
        }
        let name = match action {
            Action::Window { app: Some(app), .. } => {
                let name = Self::name(app, tools);
                self.known.contains(&name).then_some(name)
            }
            Action::Window { app: None, .. }
            | Action::Tab(_)
            | Action::PressKey(_)
            | Action::Shortcut(_)
            | Action::ReadAloud
            | Action::Write { .. } => self.front.clone(),
            _ => None,
        };
        name.map_or(Ok(()), |name| tools.await_window(&name, stopped))
    }

    /// `since`: kdy se akce začala provádět.
    fn notice(&mut self, action: &Action, since: Instant, tools: &Tools) {
        let shown = match action {
            Action::OpenApp(app) => Some(app),
            Action::Window {
                app: Some(app),
                place,
            } if *place != Place::Minimized => Some(app),
            _ => None,
        };
        if let Some(app) = shown {
            let name = Self::name(app, tools);
            self.question = self.asking.contains(&name).then_some(name);
        }
        if let Some(app) = tools.asking_since(since) {
            self.asking.push(app.clone());
            self.question = Some(app);
        }
        match action {
            Action::OpenApp(app)
            | Action::Window {
                app: Some(app),
                place: Place::Front,
            } => {
                let name = Self::name(app, tools);
                self.front = Some(name.clone());
                self.known.push(name);
            }
            Action::Window { .. }
            | Action::CloseApp(_)
            | Action::CloseAnd { .. }
            | Action::Screen(Screen::Desktop) => self.front = None,
            _ => {}
        }
    }
}

/// Věta o chybě v povelu s pořadím `at` od nuly. `None`, když stačí obecná.
fn told(said: &str, at: usize, count: usize, problem: &anyhow::Error) -> Option<String> {
    const ORDER: [crate::reply::Text; 5] = [
        crate::reply::Text("První", "first"),
        crate::reply::Text("Druhý", "second"),
        crate::reply::Text("Třetí", "third"),
        crate::reply::Text("Čtvrtý", "fourth"),
        crate::reply::Text("Pátý", "fifth"),
    ];
    if count == 1 {
        return problem.downcast_ref::<Told>().map(|t| t.0.clone());
    }
    let why = format!("{problem:#}");
    let why = why.trim_end_matches('.');
    let rest = match at + 1 < count {
        true => crate::reply::Text(" Další jsem už neudělala.", " I did not do the rest.").now(),
        false => "",
    };
    let order = ORDER.get(at)?.now();
    let told = say!(
        "{said} {order} povel se nepovedl: {why}.{rest}",
        "{said} The {order} command failed: {why}.{rest}"
    );
    Some(told.trim_start().into())
}

// jen česky: zadání pro Claude Desktop a Claude Code
const DO_IT_HERE: &str = "Proveď to v tomto projektu.";

// jen česky: zadání pro Claude Desktop a Claude Code
fn prompt_about(question: &str, answer: &str) -> String {
    format!(
        "Navazuji na rozhovor s asistentkou Lunou.\n\nPtal jsem se: {question}\n\n\
         Odpověď: {answer}\n\n"
    )
}
