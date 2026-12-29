//! Úkol na víc kroků uvnitř rozhovoru: souhlas s plánem, pauza, stop, otázky a záznam pro
//! případ, že ho Luna nedokončí. Kroky provádí [`Brain::run_plan`].

use std::{collections::BTreeSet, sync::atomic::Ordering};

use serde::{Deserialize, Serialize};

use super::{aside::asks_about_work, *};
use crate::{
    feed::{self, PlanPhase},
    plan::{Gate, OFFER, Phase, Plan, State as StepState},
};

/// Pod tímhle jménem leží v databázi záznam o rozdělaném úkolu.
pub(super) const SAVED: &str = "rozdelany_ukol";
const PAUSED_SAID: crate::reply::Text = crate::reply::Text(
    "Úkol jsem pozastavila. Řekněte „pokračuj“, nebo „ukonči úkol“.",
    "I paused the task. Say “continue”, or “end the task”.",
);
const WAITS: crate::reply::Text = crate::reply::Text(
    "Úkol čeká na vaši odpověď.",
    "The task is waiting for your answer.",
);
const DROPPED: crate::reply::Text =
    crate::reply::Text("Dobře, nechám to být.", "All right, I will leave it.");
const BUSY: crate::reply::Text = crate::reply::Text(
    "Nejdřív dodělám rozdělaný úkol, nebo řekněte „ukonči úkol“.",
    "I will finish the task in progress first, or say “end the task”.",
);
const ENDING: crate::reply::Text = crate::reply::Text(
    "Předchozí úkol ještě končí. Řekněte to prosím za chvíli znovu.",
    "The previous task is still finishing. Please say it again in a moment.",
);
const AT_PHONE: crate::reply::Text = crate::reply::Text(
    "Tenhle úkol se potvrzuje v telefonu.",
    "This task is confirmed on the phone.",
);

type Run = JoinHandle<(Plan, Option<String>, BTreeSet<String>)>;

/// Nabídnutý nebo běžící úkol. Najednou je jen jeden.
pub(super) struct Errand {
    pub plan: Plan,
    gate: Gate,
    /// Prázdné, dokud plán čeká na souhlas.
    run: Option<Run>,
    events: mpsc::UnboundedReceiver<Event>,
    pub work: Work,
    /// Otevřená otázka na údaj.
    ask: Option<oneshot::Sender<String>>,
    /// Znění poslední otázky na svolení, kterou úkol položil.
    consent: Option<String>,
    /// Kam úkol patří: telefon, ze kterého přišel, nebo počítač.
    pub phone: Option<Line>,
    /// Řeč žádosti, v ní úkol mluví, i když se mezitím mluvilo jinak.
    lang: reply::Lang,
    offered: tokio::time::Instant,
    /// Zaznělo už, že úkol stojí?
    told: bool,
    note: String,
    /// Ukončil ho uživatel, čeká se jen na doběhnutí.
    ending: bool,
    tools: Arc<Tools>,
    feed: Feed,
}

impl Errand {
    pub fn is_started(&self) -> bool {
        self.run.is_some()
    }

    /// Běží, tedy není pozastavený, skončený ani jen nabídnutý.
    pub fn is_running(&self) -> bool {
        self.is_started() && self.gate.phase() == Phase::Run
    }

    /// Čeká otázka na údaj na odpověď?
    pub fn is_asking(&self) -> bool {
        self.ask.as_ref().is_some_and(|a| !a.is_closed())
    }

    /// Řádek v přehledu prací, dokud úkol trvá.
    pub fn shown_work(&self) -> Option<&Work> {
        (self.is_started() && !self.ending).then_some(&self.work)
    }

    fn publish(&self) {
        let phase = match () {
            () if !self.is_started() => PlanPhase::Offered,
            () if self.gate.phase() == Phase::Run => PlanPhase::Running,
            () => PlanPhase::Paused,
        };
        let steps = self.plan.steps.iter();
        self.feed.set_plan((!self.ending).then(|| feed::Plan {
            id: self.plan.id,
            work: self.work.id,
            steps: steps.map(|s| (s.what.clone(), s.state.clone())).collect(),
            phase,
            note: self.note.clone(),
        }));
    }
}

impl Drop for Errand {
    fn drop(&mut self) {
        self.gate.end();
        if let Some(run) = &self.run {
            run.abort();
        }
        self.tools.plan_open.store(false, Ordering::Relaxed);
        self.feed.set_plan(None);
    }
}

/// Další událost běžícího úkolu. `None`, když doběhl.
pub(super) async fn next_event(errand: &mut Option<Errand>) -> Option<Event> {
    match errand {
        Some(errand) if errand.is_started() => errand.events.recv().await,
        _ => std::future::pending().await,
    }
}

/// Záznam o rozdělaném úkolu: co uživatel chtěl a jak daleko to je.
#[derive(Serialize, Deserialize)]
struct Saved {
    veta: String,
    kroky: Vec<(String, SavedState)>,
    cas: i64,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
enum SavedState {
    #[serde(rename = "Ceka")]
    Waiting,
    #[serde(rename = "Bezi")]
    Running,
    #[serde(rename = "Hotovo")]
    Done,
    #[serde(rename = "Neovereno")]
    Unverified,
    #[serde(rename = "Nepovedlo")]
    Failed,
}

fn saved_state(state: &StepState) -> SavedState {
    match state {
        StepState::Waiting => SavedState::Waiting,
        StepState::Running => SavedState::Running,
        StepState::Done => SavedState::Done,
        StepState::Unverified => SavedState::Unverified,
        // Důvod může nést cizí text, do záznamu nepatří.
        StepState::Failed(_) => SavedState::Failed,
    }
}

fn words(text: &str) -> Vec<String> {
    let mut words = normalize(text);
    words.retain(|w| !["luno", "luna", "prosim", "please", "uz"].contains(&w.as_str()));
    words
}

/// „Pokračuj“, i „pokračuj v úkolu“ a „continue the task“.
pub(super) fn is_go(text: &str) -> bool {
    let words = words(text);
    let rest = [
        "v", "s", "ukol", "ukolu", "ukolem", "dal", "ted", "tak", "the", "task",
    ];
    words.split_first().is_some_and(|(first, others)| {
        ["pokracuj", "pokracujte", "continue"].contains(&first.as_str())
            && others.iter().all(|w| rest.contains(&w.as_str()))
    })
}

/// „Stop“, „přestaň“, „ukonči úkol“. „Zastav hudbu“ sem nepatří.
fn is_end(text: &str) -> bool {
    const VERBS: &[&str] = &[
        "stop",
        "stopni",
        "prestan",
        "prestante",
        "ukonci",
        "ukoncete",
        "zrus",
        "zruste",
        "zastav",
        "zastavte",
        "end",
        "cancel",
    ];
    const REST: &[&str] = &[
        "to", "s", "tim", "ten", "tenhle", "cely", "ukol", "ukolu", "praci", "the", "task", "it",
    ];
    words(text).split_first().is_some_and(|(first, others)| {
        VERBS.contains(&first.as_str()) && others.iter().all(|w| REST.contains(&w.as_str()))
    })
}

/// Celá věta je odmítnutí. „Zruš budík“ ani „stop hudbu“ jím nejsou.
fn is_no(text: &str) -> bool {
    if crate::consent::is_english_refusal(text) {
        return true;
    }
    const NO: &[&str] = &[
        "ne",
        "nee",
        "nechci",
        "nedelej",
        "nedelejte",
        "nic",
        "stop",
        "zrus",
        "zruste",
        "nech",
        "nechte",
        "nesouhlasim",
        "nesouhlasi",
        "nemusis",
        "nemusite",
        "neni",
        "nespoustej",
        "nezacinej",
    ];
    const REST: &[&str] = &[
        "to", "tak", "jo", "no", "bit", "delat", "radsi", "radeji", "diki", "dekuju", "dekuji",
        "moc", "treba", "potreba", "zatim", "ted", "teda",
    ];
    let words = words(text);
    let no = |w: &String| NO.contains(&w.as_str());
    words.iter().any(no) && words.iter().all(|w| no(w) || REST.contains(&w.as_str()))
}

impl Assistant {
    /// Claude nabídl plán.
    pub(super) fn offer_plan(&mut self, plan: Plan) {
        self.turn = None;
        self.chore = None;
        if let Some(old) = self.errand.as_ref().filter(|e| e.is_started()) {
            return self.say(if old.ending { ENDING.now() } else { BUSY.now() });
        }
        // Starý musí zmizet dřív, jeho zahození by smazalo údaje nového.
        self.errand = None;
        self.tools.plan_open.store(true, Ordering::Relaxed);
        let offer = plan.offer();
        let work = Work::new(
            Chore::Plan,
            &crate::say!("Úkol: {}", "Task: {}", plan.asked),
        );
        let errand = Errand {
            plan,
            gate: Gate::default(),
            run: None,
            events: nothing(),
            work,
            ask: None,
            consent: None,
            phone: self.phone.clone(),
            lang: reply::current(),
            offered: tokio::time::Instant::now(),
            told: false,
            note: String::new(),
            ending: false,
            tools: Arc::clone(&self.tools),
            feed: self.feed.clone(),
        };
        errand.publish();
        self.errand = Some(errand);
        if self.phone.is_none()
            && let Some(show) = &self.show_window
        {
            show();
        }
        self.tell_errand(self.phone.clone(), &offer);
    }

    /// Nabídka, na kterou uživatel nestihl odpovědět, zmizí.
    pub(super) fn expire_offer(&mut self) {
        let old = |e: &Errand| !e.is_started() && e.offered.elapsed() >= OFFER;
        if self.errand.as_ref().is_some_and(old) {
            self.errand = None;
        }
    }

    /// Nabídku nahradila jiná odpověď Clauda.
    pub(super) fn drop_offer(&mut self) {
        if self.errand.as_ref().is_some_and(|e| !e.is_started()) {
            self.errand = None;
        }
    }

    /// Řekne a ukáže tam, kam úkol patří.
    fn tell_errand(&self, phone: Option<Line>, text: &str) {
        self.show_errand(phone, text, true);
    }

    /// `ours`: věta programu. Claudovu čte hlas podle textu.
    fn show_errand(&self, phone: Option<Line>, text: &str, ours: bool) {
        println!("Luna: {text}");
        self.tools.db.record("Luna", text);
        self.feed.answer(text, false, false);
        match &phone {
            Some(phone) if ours => phone.say(text),
            Some(phone) => phone.replay(text),
            None if ours => self.speak_here(text),
            None => self.speak_model(text),
        }
        if phone == self.phone {
            self.hud.set(State::Done, text);
        }
    }

    async fn start_errand(&mut self) {
        let Some(brain) = self.claim_brain().await else {
            return;
        };
        let task = brain.for_plan();
        drop(brain);
        let router = self.router.clone();
        let Some(errand) = &mut self.errand else {
            return;
        };
        let (events, received) = mpsc::unbounded_channel();
        errand.events = received;
        errand.work.since = Instant::now();
        let (plan, gate) = (errand.plan.clone(), errand.gate.clone());
        errand.run = Some(reply::within(errand.lang, || {
            reply::spawn(task.run_plan(plan, router, gate, events))
        }));
        errand.publish();
        self.hud.set(
            State::Working,
            crate::reply::Text("Pouštím se do toho", "Getting started").now(),
        );
    }

    /// Čeká otázka na svolení, kterou položil úkol?
    pub(super) fn errand_asks_consent(&self) -> bool {
        let asked = self.errand.as_ref().and_then(|e| e.consent.as_ref());
        asked == Some(&self.pending) && self.waiting.is_some()
    }

    /// Otázka na svolení, kterou úkol položil a která pořád čeká, už neplatí.
    fn drop_consent(&mut self) {
        if self.errand_asks_consent() {
            self.waiting = None;
            self.feed.settled();
            self.hud.set(State::Idle, "");
        }
    }

    /// Bere si tuhle větu plán nabídnutý až po chvíli `since`?
    pub(super) fn offer_takes(&self, text: &str, since: tokio::time::Instant) -> bool {
        let newer = |e: &Errand| !e.is_started() && e.phone == self.phone && e.offered > since;
        self.errand.as_ref().is_some_and(newer) && (is_consent(text) || is_no(text) || is_end(text))
    }

    /// Úkol stojí. Do telefonu to řekne, u počítače je to jen u plánu.
    fn errand_paused(&mut self, note: &str) {
        let Some(errand) = &mut self.errand else {
            return;
        };
        errand.ask = None;
        if !errand.told {
            errand.told = true;
            errand.note = note.into();
            if let Some(phone) = &errand.phone {
                reply::within(errand.lang, || phone.say(PAUSED_SAID.now()));
            }
        }
        errand.publish();
    }

    /// Jiný povel nebo jiné místo úkol pozastaví.
    pub(super) fn pause_errand(&mut self) {
        let Some(errand) = self.errand.as_ref().filter(|e| e.is_running()) else {
            return;
        };
        errand.gate.pause();
        self.drop_consent();
        self.errand_paused(PAUSED_SAID.now());
    }

    fn go_errand(&mut self) {
        let phone = self.phone.clone();
        let Some(errand) = &mut self.errand else {
            return;
        };
        if errand.ending || errand.gate.phase() != Phase::Paused {
            return;
        }
        errand.phone = phone;
        errand.told = false;
        errand.note.clear();
        errand.gate.go();
        errand.publish();
        self.hud.set(
            State::Working,
            crate::reply::Text("Pokračuji v úkolu", "Continuing the task").now(),
        );
    }

    /// Ukončí ho uživatel. Co je hotové, zazní, až běh skončí.
    pub(super) fn end_errand(&mut self) {
        if self.errand.as_ref().is_some_and(|e| !e.is_started()) {
            self.errand = None;
            return self.tell_errand(self.phone.clone(), DROPPED.now());
        }
        self.drop_consent();
        self.close_errand_form();
        let Some(errand) = &mut self.errand else {
            return;
        };
        errand.ending = true;
        errand.ask = None;
        errand.gate.end();
        errand.publish();
        self.erase_saved();
    }

    /// Nový rozhovor nebo anonymní režim: úkol končí bez hlášení a nic po něm nezůstane.
    pub(super) fn forget_errand(&mut self) {
        self.drop_consent();
        self.close_errand_form();
        self.errand = None;
        self.erase_saved();
    }

    fn erase_saved(&self) {
        if let Err(e) = self.tools.db.erase(SAVED) {
            crate::problem!("rozdělaný úkol: {e:#}"; "unfinished task: {e:#}");
        }
    }

    fn save_errand(&self) {
        let Some(errand) = self.errand.as_ref().filter(|e| !e.ending) else {
            return;
        };
        if self.tools.db.is_anonymous() {
            return;
        }
        let steps = errand.plan.steps.iter();
        let saved = Saved {
            veta: errand.plan.asked.clone(),
            kroky: steps
                .map(|s| (s.what.clone(), saved_state(&s.state)))
                .collect(),
            cas: Now::local().stamp(),
        };
        if let Err(e) = self.tools.db.save(SAVED, &[saved]) {
            crate::problem!("rozdělaný úkol: {e:#}"; "unfinished task: {e:#}");
        }
    }

    /// Po startu řekne, který úkol se minule nedokončil. Nic neprovádí.
    pub(super) fn tell_unfinished(&mut self) {
        if self.errand.is_some() {
            return;
        }
        let saved: Vec<Saved> = self.tools.db.load(SAVED).unwrap_or_else(|e| {
            crate::problem!("rozdělaný úkol: {e:#}"; "unfinished task: {e:#}");
            Vec::new()
        });
        self.erase_saved();
        let Some(saved) = saved.into_iter().next() else {
            return;
        };
        let part = |lead: &str, wanted: &[SavedState]| {
            let steps = saved.kroky.iter().filter(|(_, s)| wanted.contains(s));
            let steps: Vec<&str> = steps
                .map(|(what, _)| what.trim().trim_end_matches('.'))
                .collect();
            match steps.is_empty() {
                true => String::new(),
                false => format!(" {lead}: {}.", steps.join("; ")),
            }
        };
        let told = crate::say!(
            "Minule jsem nedokončila úkol {}.{}{}{}",
            "Last time I did not finish the task {}.{}{}{}",
            saved.veta.trim().trim_end_matches('.'),
            part(
                crate::reply::Text("Hotové je", "Done").now(),
                &[SavedState::Done]
            ),
            part(
                crate::reply::Text("Neověřeno", "Not verified").now(),
                &[SavedState::Running, SavedState::Unverified]
            ),
            part(
                crate::reply::Text("Zbývá", "Left").now(),
                &[SavedState::Waiting, SavedState::Failed]
            ),
        );
        self.tell_errand(None, &told);
    }

    /// Slova o úkolu a odpověď na jeho otázku. Jiná věta běžící úkol pozastaví a jde dál
    /// obvyklou cestou. `dialog`: věta patří otázce zavírané aplikace. `game`: čekala otázka
    /// hry. `consent`: úkol čekal na svolení a tahle věta otázku zahodila.
    pub(super) async fn errand_hears(
        &mut self,
        text: &str,
        dialog: bool,
        game: bool,
        consent: bool,
    ) -> bool {
        let Some(errand) = &mut self.errand else {
            return false;
        };
        let started = errand.is_started();
        if !dialog && is_end(text) {
            errand.phone.clone_from(&self.phone);
            self.end_errand();
            return true;
        }
        if !started {
            // Souhlas a úprava platí jen tam, kde nabídka zazněla.
            if dialog || game || errand.phone != self.phone {
                return false;
            }
            if is_consent(text) {
                self.start_errand().await;
                return true;
            }
            if is_no(text) {
                self.end_errand();
                return true;
            }
            let command = guard::after_no(text);
            let Some(said) = errand.plan.edit(command.unwrap_or(text)) else {
                // „Ne, ztlum zvuk“: nabídka padá a povel se provede.
                if command.is_some() {
                    self.errand = None;
                }
                return false;
            };
            if errand.plan.steps.is_empty() {
                self.errand = None;
            } else {
                errand.offered = tokio::time::Instant::now();
                errand.publish();
            }
            self.tell_errand(self.phone.clone(), &said);
            return true;
        }
        if !dialog && is_go(text) {
            self.go_errand();
            return true;
        }
        // Zjistí se před `take`, ten otázku na údaj zahodí, i když věta odpovědí není.
        let asking = errand.is_asking();
        if let Some(answer) = errand.ask.take().filter(|a| !a.is_closed())
            && !dialog
            && local::find(text, &self.tools).is_none()
            && !guard::is_command(text)
        {
            let _ = answer.send(text.into());
            self.hud.set(
                State::Working,
                crate::reply::Text("Pokračuji v úkolu", "Continuing the task").now(),
            );
            return true;
        }
        // „Jak jsi daleko?“ úkol nezastaví, odpoví na to `tells_works`.
        if dialog || consent || asking || asks_about_work(text).is_none() {
            self.pause_errand();
        }
        false
    }

    /// Tlačítko v okně.
    pub(super) async fn on_plan_order(&mut self, order: PlanOrder) {
        let (PlanOrder::Start(id) | PlanOrder::Go(id) | PlanOrder::End(id)) = order;
        let Some(errand) = self.errand.as_ref().filter(|e| e.plan.id == id) else {
            return;
        };
        let (started, at_phone) = (errand.is_started(), errand.phone.is_some());
        if at_phone && !matches!(order, PlanOrder::End(_)) {
            self.feed.answer(AT_PHONE.now(), false, false);
            return self.speak_here(AT_PHONE.now());
        }
        // Před přesunem rozhovoru, ten by úkol pozastavil a telefonu nabídl „pokračuj“.
        if started && matches!(order, PlanOrder::End(_)) {
            return self.end_errand();
        }
        self.switch_to(None).await;
        match order {
            PlanOrder::End(_) => self.end_errand(),
            PlanOrder::Start(_) if !started => self.start_errand().await,
            PlanOrder::Go(_) if started => self.go_errand(),
            _ => {}
        }
    }

    /// Událost běžícího úkolu; `None`, když doběhl.
    pub(super) async fn on_errand_event(&mut self, event: Option<Event>) {
        let Some(event) = event else {
            return self.finish_errand().await;
        };
        let lang = self.errand.as_ref().map_or_else(reply::current, |e| e.lang);
        reply::within(lang, || self.errand_event(event));
    }

    fn errand_event(&mut self, event: Event) {
        let Some(errand) = &mut self.errand else {
            return;
        };
        let phone = errand.phone.clone();
        // Otázka, která čekala ve frontě, zatímco se úkol pozastavil, se po „pokračuj“ položí
        // znovu. Zahozená odpověď je ticho.
        let runs = errand.is_running();
        match event {
            Event::Step { plan } => {
                errand.plan = plan;
                errand.publish();
                self.save_errand();
            }
            Event::Confirm { ref answer, .. } if !runs || answer.is_closed() => {}
            Event::Confirm { ref question, .. } => {
                errand.consent = Some(question.clone());
                if self.phone != phone {
                    self.place(phone);
                }
                self.confirm(event);
            }
            // I pozastavený úkol: zahozený formulář by ho ukončil.
            Event::Form { form, answer } if !errand.ending && !answer.is_closed() => {
                if phone.is_some() {
                    let _ = answer.send(crate::brain::FormReply::InWords);
                    return;
                }
                if self.phone != phone {
                    self.place(phone);
                }
                if self.claude_form(form, answer, true) {
                    self.tell_errand(
                        None,
                        crate::reply::Text(
                            "Vyplňte mi to v okně, nebo mi to řekněte.",
                            "Fill it in for me in the window, or tell me.",
                        )
                        .now(),
                    );
                }
            }
            Event::Ask { question, answer } if runs && !answer.is_closed() => {
                errand.ask = Some(answer);
                if phone.is_none() {
                    self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
                    // Podle `said` se poslouchá i po domluvení, jako v `ask_when`.
                    self.said.clone_from(&question);
                }
                self.show_errand(phone, &question, false);
            }
            Event::Paused(_) if errand.gate.phase() == Phase::Paused => {
                self.errand_paused(WAITS.now());
                // Výsledek jiného povelu na ukazateli zůstane.
                if matches!(self.hud.state(), State::Confirm | State::Working) {
                    self.hud.set(State::Idle, "");
                }
            }
            Event::Working(what) if runs && self.phone == phone => {
                self.hud.set(State::Working, what);
            }
            Event::Sentence(text) => self.show_errand(phone, &text, false),
            Event::Program(text) => self.tell_errand(phone, &text),
            Event::Told { shown, .. } => self.tell_errand(phone, &shown),
            _ => {}
        }
    }

    async fn finish_errand(&mut self) {
        let Some(mut errand) = self.errand.take() else {
            return;
        };
        let Some(run) = errand.run.take() else {
            return;
        };
        let (plan, why) = match run.await {
            Ok((plan, why, sources)) => {
                if let Some(brain) = self.brain.clone()
                    && !sources.is_empty()
                {
                    // Zámek může držet odložená otázka, hlavní smyčka na ni nečeká.
                    match brain.clone().try_lock_owned() {
                        Ok(mut brain) => brain.add_sources(sources),
                        Err(_) => {
                            // bez odpovědi: jen poznámka, odkud v rozhovoru jsou cizí texty
                            crate::reply::spawn(
                                async move { brain.lock().await.add_sources(sources) },
                            );
                        }
                    }
                }
                (plan, why)
            }
            Err(e) => {
                self.fail(&crate::say!("úkol: {e}", "task: {e}"));
                (
                    errand.plan.clone(),
                    Some(
                        crate::reply::Text("vnitřní chyba", "internal error")
                            .now()
                            .to_string(),
                    ),
                )
            }
        };
        let whole = plan.steps.iter().all(|s| s.state != StepState::Waiting);
        // Po dlouhé pauze záznam zůstane, po startu se ohlásí.
        if errand.ending || why.is_some() || whole {
            self.erase_saved();
        }
        reply::within(errand.lang, || {
            self.tell_errand(errand.phone.clone(), &plan.report(why.as_deref()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_is_ended_by_cancel() {
        for text in ["Cancel.", "Cancel the task.", "cancel it"] {
            assert!(is_end(text), "{text}");
        }
        assert!(!is_end("cancel the reminder"));
    }
}
