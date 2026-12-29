//! Co Luna dělá sama od sebe: hlídá čas, ohlašuje a poučí se z rozhovorů.

use super::*;

impl Assistant {
    pub(super) async fn tick(&mut self) {
        // Po čase štítky zmizí samy.
        self.tools.numbers_shown();
        if self
            .waiting
            .as_ref()
            .is_some_and(oneshot::Sender::is_closed)
        {
            self.waiting = None;
            let missed = format!("bez odpovědi: {}", self.question); // jen česky: záznam
            self.tools.db.record("souhlas", &missed);
        }
        // Nevyzvednuté věty čekají, až uživatel domluví.
        if self.turn.as_ref().is_some_and(JoinHandle::is_finished) && self.answers.is_empty() {
            if self.by_claude && self.said.trim_end().ends_with('?') {
                self.claude_asked = Some(Instant::now());
            }
            let result = self.turn.take().unwrap().await;
            if matches!(result, Ok(Ok(()))) && !self.said.is_empty() {
                let who = if self.by_claude { "Claude" } else { "Luna" };
                let shown = self.feed.formatted(&self.said);
                let at = Now::local().stamp();
                self.tools
                    .db
                    .record_shown(at, who, &self.said, shown.as_deref());
                self.remember(self.said.trim().into(), self.by_claude);
            }
            match result {
                Ok(Err(e)) => {
                    self.fail(&format!("{e:#}"));
                    self.speak(&say!(
                        "Omlouvám se, to se nepovedlo.",
                        "Sorry, that did not work."
                    ));
                }
                Err(e) if e.is_panic() => self.fail(INTERNAL.now()),
                _ if self.said.is_empty() => self.hud.set(State::Idle, ""),
                _ if self.speaker.as_ref().is_some_and(Speaker::is_busy) => {}
                _ => self.hud.set(State::Done, self.said.trim()),
            }
        }
        let speaking = self.speaker.as_ref().is_some_and(Speaker::is_busy);
        self.measure(speaking);
        // Ve hře by se ztišila celá hra.
        let quiet = self.store.get().ztisit_hudbu && self.games.playing().is_none();
        let heard = speaking || self.ear.is_user_talking() || self.hud.state() == State::Listening;
        let thinks = self.turn.is_some() && self.phone.is_none();
        let change = self
            .hush
            .update(quiet && heard, quiet && thinks, Instant::now());
        change.into_iter().for_each(duck::quiet);
        if self.is_awaited(heard, Instant::now())
            && self.speaker.is_some()
            && self.store.get().zvuk_premysleni
        {
            crate::speech::pulse();
        }
        if self.turn.is_none() && speaking && self.said.trim_end().ends_with('?') {
            self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
        }
        // Na otázku z telefonu mikrofon u počítače nečeká, řeč v místnosti by ji zrušila.
        let expecting = self.waiting.is_some()
            || self.game_question.is_some()
            || self.is_choosing()
            || self.expects_until.is_some_and(|t| t > Instant::now());
        let asking = self.waiting.is_some() || self.game_question.is_some();
        self.ear.update(Situation {
            expecting: (expecting || self.is_dictating()) && self.phone.is_none(),
            asking: asking && self.phone.is_none(),
            speaking: self.speaker.as_ref().is_some_and(|s| s.current().is_some()),
            busy: self.turn.is_some() || speaking,
            patience: self.patience,
            wait: self.wait,
        });
        if self.last_upkeep.elapsed() > Duration::from_secs(1) {
            self.last_upkeep = Instant::now();
            // Ve hře se mluví na spoluhráče, tam je oslovení potřeba vždy.
            self.patience = if self.games.playing().is_some() {
                0
            } else {
                self.store.get().rozhovor_sekund
            };
            self.wait = self.store.get().wait();
            self.router.tick();
            // Co Luna říká sama, je v jazyce aplikace; položka s vlastní řečí ho přebije.
            let lang = self.store.get().jazyk;
            reply::scope(lang, self.look_back()).await;
            let quiet = self.turn.is_none() && !speaking && self.games.playing().is_none();
            reply::within(lang, || self.tools.proton.tick(&self.tools));
            self.tools.foreign.tick();
            self.tidy_up(quiet).await;
            self.papers.tick(&self.tools.db, &self.router, quiet).await;
            if quiet && self.tools.backup.is_due(Now::local()) {
                let tools = Arc::clone(&self.tools);
                reply::within(lang, || {
                    reply::spawn_blocking(move || {
                        if let Err(e) = tools.backup.keep_up(Now::local()) {
                            crate::problem!("záloha paměti: {e:#}"; "memory backup: {e:#}");
                        }
                    })
                });
            }
            if let Some(owner) = self.ear.take_fresh_owner()
                && let Err(e) = self.tools.db.save(crate::voiceprint::LIST, &[owner])
            {
                crate::problem!(
                    "otisk hlasu nejde uložit: {e:#}";
                    "the voiceprint cannot be saved: {e:#}"
                );
            }
            self.run_routine().await;
            self.watch_dictation();
            self.greet();
            self.offer_conversion();
            reply::within(lang, || self.alert());
            if self.tools.watches.is_due()
                && self.watching.as_ref().is_none_or(JoinHandle::is_finished)
            {
                let tools = Arc::clone(&self.tools);
                let look = move || tools.check_watches();
                self.watching = Some(crate::reply::spawn_blocking(look));
            }
            if self.tools.focus.is_due() {
                let tools = Arc::clone(&self.tools);
                crate::reply::spawn_blocking(move || tools.check_focus());
            }
            if let Some(upcoming) = reply::within(lang, || self.tools.upcoming()) {
                // Telefon si plán čte sám, řeč mu neposíláme.
                let upcoming: Vec<_> = upcoming
                    .into_iter()
                    .map(|(at, text, _)| (at, text))
                    .collect();
                let reminders = &self.tools.reminders;
                self.phones.plan(&upcoming, reminders.waits_for_home());
                let has_phone = !self.phones.list().is_empty();
                reminders
                    .has_phone
                    .store(has_phone, std::sync::atomic::Ordering::Relaxed);
            }
            // Chyba počká, až bude na obrazovce místo.
            if self.waiting.is_none()
                && self.game_question.is_none()
                && matches!(self.hud.state(), State::Idle | State::Open)
                && let Some(problem) = self.speaker.as_ref().and_then(Speaker::problem)
            {
                self.fail(&reply::within(lang, || problem.now().to_string()));
            }
        }
        let open = self.ear.is_open();
        if std::mem::replace(&mut self.was_open, open) != open {
            self.chime(open);
        }
        let shown = self.hud.state();
        // Do nahrávání časovač nemluví, počká na jeho konec.
        if shown != State::Listening {
            let own = self.store.get().jazyk;
            for (notice, hidden, lang) in reply::within(own, || self.tools.due()) {
                if !hidden {
                    self.tools.db.record("Luna", &notice);
                }
                println!("Luna: {notice}");
                self.feed.answer(&notice, false, false);
                reply::within(lang, || {
                    self.speak_here(&notice);
                    if !hidden {
                        self.phones.notice(&notice);
                    }
                });
                self.hud.set(State::Done, &notice);
                // Zůstane v centru oznámení, i když u počítače nikdo není.
                #[cfg(all(windows, not(test)))]
                if !hidden {
                    crate::tray::notify(&notice);
                }
            }
            reply::within(own, || {
                if let Err(e) = self.tools.power_off_if_due() {
                    self.fail(&format!("{e:#}"));
                }
            });
        }
        if self
            .game_question
            .as_ref()
            .is_some_and(|(_, until)| *until < Instant::now())
            && shown != State::Listening
        {
            self.game_question = None;
            if shown == State::Confirm {
                self.hud.set(State::Idle, "");
            }
        }
        // Otázka i nahrávání zůstávají vidět, i když Luna zrovna mluví.
        if self.waiting.is_some() || self.game_question.is_some() || shown == State::Listening {
            return;
        }
        if let Some(sentence) = self.speaker.as_ref().and_then(Speaker::current) {
            self.hud.set(State::Speaking, &sentence);
        } else if self.turn.is_none()
            && !self.speaker.as_ref().is_some_and(Speaker::is_busy)
            && matches!(shown, State::Speaking | State::Confirm)
        {
            self.hud.set(State::Idle, "");
        } else if (self.ear.is_open() || self.is_dictating()) && shown == State::Idle {
            self.hud.set(State::Open, "");
        } else if !(self.ear.is_open() || self.is_dictating()) && shown == State::Open {
            self.hud.set(State::Idle, "");
        }
    }

    /// Zapíše, jak dlouho uživatel čekal, jakmile odpověď začne znít nebo úloha skončí.
    fn measure(&mut self, speaking: bool) {
        let marks = self.speaker.as_ref().map(Speaker::first);
        let (said, sounded) = marks.unwrap_or_default();
        let over = self.turn.is_none() && !speaking && self.answers.is_empty();
        if (sounded.is_some() || over)
            && let Some(running) = self.running.take()
        {
            let who = match self.router.used() {
                _ if self.by_claude => Who::Claude,
                Some(_) => Who::Mistni,
                None => Who::Pevne,
            };
            let said = said.unwrap_or_else(Instant::now);
            self.tools.pace.add(running.done(who, said, sounded));
        }
    }

    /// Čeká uživatel u počítače na odpověď v tichu tak dlouho, že se má ozvat ťuknutí?
    /// `heard`: něco právě říká on nebo Luna.
    pub(super) fn is_awaited(&mut self, heard: bool, now: Instant) -> bool {
        // Na otázku o svolení čeká naopak Luna. Kdo se ptá z telefonu, u počítače nesedí.
        let asks = self.waiting.is_some() || self.game_question.is_some();
        let waits = self.turn.is_some() && self.phone.is_none() && !asks && !heard;
        self.pulse.update(waits, now)
    }

    /// Dá uchem poznat, jestli Luna poslouchá i bez oslovení.
    pub(super) fn chime(&mut self, starts: bool) {
        // Zavolání jménem rozhovor zároveň začíná, stačí cinknout jednou.
        let again = starts && self.chimed_at.is_some_and(|at| at.elapsed().as_secs() < 1);
        if self.speaker.is_some() && self.store.get().zvuky && !again {
            crate::speech::chime(starts);
            self.chimed_at = starts.then(Instant::now);
        }
    }

    /// Provede rutinu, na kterou přišel čas. Rozhovoru do řeči neskočí, chvíli počká.
    async fn run_routine(&mut self) {
        let busy = self.turn.is_some()
            || self.waiting.is_some()
            || self.game_question.is_some()
            || self.is_choosing()
            || self.is_dictating()
            || self.hud.state() == State::Listening
            // Věta rutiny by úkolu posloužila jako odpověď uživatele.
            || self.errand.as_ref().is_some_and(errand::Errand::is_asking)
            // Každá věta vypínání ruší, rutina to udělat nesmí.
            || self.tools.is_powering_off()
            || self.speaker.as_ref().is_some_and(Speaker::is_busy);
        if busy {
            return;
        }
        if let Some((sentence, lang)) = self.tools.routines.due_in(Now::local()) {
            crate::note!("Rutina: {sentence}"; "Routine: {sentence}");
            // Odpověď i případná otázka patří k počítači, ne telefonu z minulého povelu.
            self.phone = None;
            reply::set(lang);
            self.keeps_language = true;
            self.hear(&sentence).await;
            // Na rutinu nikdo nečeká.
            self.running = None;
        }
    }

    /// „Vyhodnoť rozhovory“
    pub(super) fn look_back_now(&mut self) {
        let settings = self.store.get();
        if settings.anonymni {
            return self.finish(NOT_SAVED.now());
        }
        if !(settings.uceni && settings.zaznam && settings.mistni_model) {
            return self.finish(&say!(
                "Učení, záznam nebo místní model máte v nastavení vypnuté.",
                "Learning, the log or the local model is turned off in your settings."
            ));
        }
        self.look_back_asked = Some(reply::current());
        self.look_back_at = Some(Instant::now());
        self.look_back_by = self.look_back_at;
        self.finish(&say!(
            "Projdu si, o čem jsme mluvili.",
            "I will go over what we talked about."
        ));
    }

    /// Prověří, jestli všechno funguje. Trvá to i několik vteřin, výsledek přijde jako odpověď.
    pub(super) fn check_up(&mut self) {
        self.hud
            .set(State::Working, &say!("Kontroluji se", "Checking myself"));
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        let speaker = self.speaker.as_ref();
        let mut parts = checkup::Parts {
            settings: self.store.get(),
            tools: Arc::clone(&self.tools),
            router: self.router.clone(),
            ear: self.ear.clone(),
            phones: self.phones.clone(),
            hex: self.hex.clone(),
            voice: speaker.map_or_else(
                || {
                    let why = if self.quiet {
                        crate::checkup::QUIET
                    } else {
                        crate::reply::Text("nejde spustit", "it cannot be started")
                    };
                    Some(Later::new(|| why.now().into()))
                },
                Speaker::problem,
            ),
            claude: None,
        };
        let brain = self.brain.clone();
        self.turn = Some(crate::reply::spawn(async move {
            if let Some(brain) = brain {
                let brain = brain.lock().await;
                let done = tokio::time::timeout(Duration::from_secs(15), brain.check()).await;
                parts.claude = Some(match done {
                    Ok(done) => done.map_err(|e| Later::new(|| format!("{e:#}"))),
                    Err(_) => Err(Later::new(|| say!("neodpovídá", "not responding"))),
                });
            }
            let found = checkup::run(parts).await;
            let [cs, en] = found.each_ref().map(|all| checkup::written(all));
            // jiné údaje: týž výsledek v každé řeči
            crate::note!("{cs}"; "{en}");
            let said = checkup::spoken(&found[usize::from(reply::current() == Lang::En)]);
            let _ = events.send(Event::Local(Local::Say(said)));
            Ok(())
        }));
    }

    /// Pravidelně si projde rozhovory a poučí se z nich, viz [`reflection`].
    pub(super) async fn look_back(&mut self) {
        if let Some(done) = self.looking_back.take_if(|t| t.is_finished()) {
            let asked = self.look_back_asked.take();
            reply::set(asked.unwrap_or_default());
            let said = match done.await {
                Ok(Ok(Some(report))) => {
                    for new in &report.nove {
                        crate::note!("Poučila jsem se: {new}"; "I have learned: {new}");
                        self.tools.db.record("učení", new); // jen česky: druh záznamu
                    }
                    report.sentence()
                }
                Ok(Ok(None)) => {
                    let again = Instant::now() + RETRY;
                    self.look_back_at.get_or_insert(again);
                    self.look_back_by.get_or_insert(again);
                    say!(
                        "Místní model teď nemám v paměti karty, projdu si to později.",
                        "The local model is not in the graphics memory now, I will go over it later."
                    )
                }
                Ok(Err(e)) => {
                    crate::problem!("poučení: {e:#}"; "learning: {e:#}");
                    say!(
                        "Rozhovory se mi projít nepovedlo.",
                        "I could not go over the conversations."
                    )
                }
                Err(e) => {
                    crate::problem!("poučení: {e}"; "learning: {e}");
                    say!(
                        "Rozhovory se mi projít nepovedlo.",
                        "I could not go over the conversations."
                    )
                }
            };
            if asked.is_some() && self.turn.is_none() {
                self.finish(&said);
            }
        }
        let past = |at: Option<Instant>| at.is_some_and(|at| at <= Instant::now());
        let overdue = past(self.look_back_by);
        let settings = self.store.get();
        if !(overdue || past(self.look_back_at) && !self.ear.is_open())
            || self.turn.is_some()
            || self.looking_back.is_some()
            || self.speaker.as_ref().is_some_and(Speaker::is_busy)
            || self.games.playing().is_some()
            || settings.anonymni
            || !(settings.uceni && settings.zaznam && settings.mistni_model)
        {
            return;
        }
        self.look_back_at = None;
        self.look_back_by = None;
        let (tools, router) = (Arc::clone(&self.tools), self.router.clone());
        self.looking_back = Some(crate::reply::spawn(async move {
            reflection::look_back(&tools, &router).await
        }));
    }
}
