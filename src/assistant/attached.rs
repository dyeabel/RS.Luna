//! Fotky, soubory, texty a odkazy z telefonu a povely, které mají něco otevřít v něm.

use super::*;
use crate::{
    attached::Wish,
    on_phone::{self, ClockWish, Open},
    phone::Opened,
    reply::{self, Lang},
    when::Repeat,
};

/// Jak dlouho se jde ptát dál na poslední přílohu.
pub(super) const REMEMBERED: Duration = Duration::from_secs(10 * 60);
/// Jak dlouho se čeká, až telefon přání potvrdí.
const CONFIRMED_IN: Duration = Duration::from_secs(5);
const READING: reply::Text = reply::Text("Čtu si to", "Reading it");

impl Assistant {
    /// Příloha, na kterou se věta ptá, i když ji tentokrát nemá u sebe.
    pub(super) fn more_about(&self, text: &str) -> Option<Attached> {
        let (attached, at) = self.seen.as_ref()?;
        let asks = !guard::has(text, &["schrank", "schranc"])
            && if attached.photos.is_empty() {
                crate::attached::is_about_file(text)
            } else {
                sight::wanted(text) == Some(sight::Source::Clipboard)
            };
        (asks && at.elapsed() < REMEMBERED && self.waiting.is_none()).then(|| Attached {
            remembered: true,
            ..attached.clone()
        })
    }

    /// Pošle do telefonu poslední nakreslený obrázek.
    pub(super) fn picture_to_phone(&mut self, text: &str) -> bool {
        let last = self.history.last();
        let just_drawn = last.is_some_and(|e| e.pictured);
        if !crate::drawing::wants_on_phone(text, just_drawn) {
            return false;
        }
        self.asked = text.to_string();
        self.hud.source(LOCALLY);
        self.router.count(false);
        let drawn = self.tools.drawn.lock().unwrap().clone();
        let picture = drawn.and_then(|d| Some((d.prompt.czech, d.picture?)));
        let Some((what, picture)) = picture else {
            self.finish(&say!(
                "Od spuštění jsem ještě nic nenakreslila.",
                "I have not drawn anything since I started."
            ));
            return true;
        };
        let sent = match &self.phone {
            Some(phone) if phone.shows_pictures() => {
                phone.picture(&what, &picture);
                true
            }
            _ => self.phones.picture(&what, &picture),
        };
        self.finish(&match sent {
            true => say!(
                "Obrázek je v telefonu, najdete ho v rozhovoru.",
                "The picture is on your phone, you will find it in the conversation."
            ),
            false => say!(
                "Telefon s aplikací, která umí obrázky, se mi ještě neozval. \
                 Otevřete ji a řekněte mi to znovu.",
                "No phone with an app that shows pictures has connected yet. \
                 Open it and tell me again."
            ),
        });
        true
    }

    /// Otevře v telefonu, co v něm uživatel otevřít chtěl.
    pub(super) fn open_on_phone(&mut self, text: &str) -> bool {
        if self.clock_on_phone(text) {
            return true;
        }
        let here = self.phone.as_ref().is_some_and(Line::opens_here);
        let Some(open) = on_phone::wanted(text, here) else {
            return false;
        };
        // „Pusť kalkulačku“ je program v počítači, i když hudba patří do telefonu.
        if let on_phone::Open::Play { what, app: None } = &open
            && !on_phone::is_named(text)
            && self.tools.find_app(what).is_ok()
        {
            return false;
        }
        self.asked = text.to_string();
        self.hud.source(LOCALLY);
        let Some(phone) = self.phone.clone() else {
            self.finish(&say!(
                "V telefonu něco otevřu, jen když mi to řeknete přímo z něj.",
                "I only open things on the phone when you ask from it."
            ));
            return true;
        };
        self.router.count(false);
        // Na pozadí Android otevřít nic nedovolí, jak to dopadlo, řekne telefon.
        if !phone.is_open() {
            self.order_from(&phone, open);
            return true;
        }
        // Telefon hned přepne jinam a další zprávy by si přečetl až po návratu.
        self.finish(&open.said());
        self.tools.undo.begin();
        self.tools
            .undo
            .push(Step::Never(crate::on_phone::OPENED_THERE));
        if !phone.open(&open) {
            self.fail(&say!(
                "telefon není připojený",
                "the phone is not connected"
            ));
        }
        true
    }

    /// Umí telefon, ze kterého věta přišla, nastavit budík?
    fn phone_sets_alarms(&self) -> bool {
        self.phone.as_ref().is_some_and(Line::sets_alarms)
    }

    /// Budík a časovač v Hodinách telefonu.
    fn clock_on_phone(&mut self, text: &str) -> bool {
        let Some(wish) = on_phone::clock(text, self.phone_sets_alarms(), Now::local()) else {
            return false;
        };
        self.asked = text.to_string();
        self.hud.source(LOCALLY);
        self.router.count(false);
        match wish {
            ClockWish::Open(open) => self.order_on_phone(open),
            ClockWish::TooLong => self.finish(&say!(
                "Časovač v telefonu umím nejvýš na 24 hodin.",
                "A timer on the phone can be 24 hours at most."
            )),
            ClockWish::NoCancel => {
                self.finish(&say!(
                    "Časovač v telefonu zrušit neumím, zrušte ho v Hodinách.",
                    "I cannot cancel a timer on the phone, cancel it in the Clock app."
                ));
            }
            ClockWish::Later { .. } if self.store.is_anonymous() => self.finish(NOT_SAVED.now()),
            ClockWish::Later { at, label } => {
                self.tools.undo.begin();
                let done = self.tools.run(&Action::Remind {
                    at,
                    text: label,
                    repeat: Repeat::Jednou,
                    home: false,
                });
                self.finish(&match done {
                    Ok(said) => say!(
                        "Budík v telefonu umím jen na nejbližší den, \
                         proto vám to připomenu sama. {said}",
                        "An alarm on the phone only works for the next day, \
                         so I will remind you myself. {said}"
                    ),
                    Err(e) => say!("Nejde to: {e:#}.", "That does not work: {e:#}."),
                });
            }
            ClockWish::AskWhen { question } => {
                // Na hodinu se ptá, jen když ji bude kam nastavit.
                let alarm = Open::Alarm {
                    hour: 0,
                    minute: 0,
                    days: 0,
                    label: String::new(),
                };
                match self.clock_phone(&alarm) {
                    // jen česky: věta se přečte znovu, až zazní čas
                    Ok(_) => self.ask_when(question, "nastav v telefonu budík".into()), // jen česky: věta k rozpoznání
                    Err(why) => self.finish(&why),
                }
            }
        }
        true
    }

    /// Telefon, který má přání splnit: ten, ze kterého zaznělo, u počítače nejbližší. Jinak
    /// proč to nejde.
    fn clock_phone(&self, open: &Open) -> Result<Line, String> {
        let Some(line) = self.phone.clone().or_else(|| self.phones.nearest()) else {
            return Err(open.refused(NO_PHONE.now()));
        };
        // Co aplikace umí, se ví, až když se ozve.
        if !line.is_connected() {
            return Err(open.unreachable());
        }
        if !line.sets_alarms() {
            let old = say!(
                "Tohle umí až novější verze aplikace v telefonu.",
                "Only a newer version of the phone app can do this."
            );
            return Err(open.refused(&old));
        }
        Ok(line)
    }

    /// Přání pro Hodiny v telefonu.
    fn order_on_phone(&mut self, open: Open) {
        match self.clock_phone(&open) {
            Ok(line) => self.order_from(&line, open),
            Err(why) => self.finish(&why),
        }
    }

    /// Pošle přání do telefonu a řekne, jak to dopadlo, až to telefon potvrdí.
    fn order_from(&mut self, line: &Line, open: Open) {
        let Some(opened) = line.order(&open) else {
            return self.finish(&open.unreachable());
        };
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        let label = say!("Čekám na telefon", "Waiting for the phone");
        self.hud.set(State::Working, &label);
        self.chore = Some(Work::new(Chore::Phone, &label));
        let tools = Arc::clone(&self.tools);
        self.turn = Some(crate::reply::spawn(async move {
            let said = match tokio::time::timeout(CONFIRMED_IN, opened).await {
                Ok(Ok(Opened::Done)) => {
                    tools.undo.begin();
                    tools.undo.push(Step::Never(open.never()));
                    open.said()
                }
                Ok(Ok(Opened::Waiting)) => open.waiting().into(),
                Ok(Ok(Opened::Failed(why))) => open.refused(&why),
                Ok(Err(_)) | Err(_) => open.unsure(),
            };
            let _ = events.send(Event::Local(Local::Say(said)));
            Ok(())
        }));
    }

    /// „Zruš budík“ z telefonu, když Luna žádný takový nemá: nejspíš je v Hodinách.
    pub(super) fn alarms_on_phone(&mut self, text: &str, local: Option<&Local>) -> bool {
        let Some(Local::Do(Action::CancelReminder(query))) = local else {
            return false;
        };
        let ready = self.phone_sets_alarms() && self.phone.as_ref().is_some_and(Line::is_connected);
        if !ready
            || on_phone::without_place(text).1 == Some(false)
            || !query.contains("budik")
            || !self
                .tools
                .reminders
                .matching(query, Now::local())
                .is_empty()
        {
            return false;
        }
        self.asked = text.to_string();
        self.hud.source(LOCALLY);
        self.router.count(false);
        self.order_on_phone(Open::Alarms);
        true
    }

    /// Uloží přílohu do stažených souborů a na přání ji otevře. Vrátí, co na to říct.
    fn save(&self, attached: &Attached, open: bool) -> String {
        // Jméno souboru je česky i po anglickém povelu.
        let day = reply::within(Lang::Cs, || Now::local().date()).replace(' ', "");
        let photos = attached
            .photos
            .iter()
            .map(|p| (format!("Fotka {day}.jpg"), p));
        let files = attached.files.iter().map(|f| (f.name.clone(), &f.data));
        for (name, data) in photos.chain(files) {
            let path = match self.tools.save(&name, data) {
                Ok(path) => path,
                Err(e) => return say!("Uložit to nejde: {e:#}.", "I cannot save it: {e:#}."),
            };
            if open && !crate::places::is_safe_file(&path) {
                return say!(
                    "Uložila jsem to do stažených souborů, ale tenhle druh sama neotevírám.",
                    "I saved it to Downloads, but I do not open this kind myself."
                );
            }
            if open && let Err(e) = self.tools.open_place(&path) {
                return say!(
                    "Uložila jsem to do stažených souborů, ale otevřít to nejde: {e:#}.",
                    "I saved it to Downloads, but I cannot open it: {e:#}."
                );
            }
        }
        match open {
            true => say!(
                "Mám to uložené ve stažených souborech a otevírám to.",
                "I saved it to Downloads and I am opening it."
            ),
            false => say!(
                "Máte to ve stažených souborech.",
                "It is in your Downloads."
            ),
        }
    }

    /// Věta s přílohou. Odpovídá místní model, Claude jen po svolení.
    pub(super) async fn hear_with(&mut self, text: String, mut attached: Attached) {
        self.tools.next_sentence();
        let wordless = text.is_empty();
        let text = match wordless {
            true => attached.question().to_string(),
            false => text,
        };
        // Ani po větě s přílohou už „pošli to podrobněji“ snímky nemyslí.
        self.shared_screens = None;
        let what = attached.name();
        if !self.store.is_anonymous() {
            println!("Telefon: {text} (+ {what})");
        }
        self.feed.push(Kind::Phone, &format!("{text} (+ {what})"));
        // Obsah do záznamu nepatří.
        self.tools
            .db
            .record("uživatel", &format!("{text} (+ {what})")); // jen česky: druh záznamu
        self.look_back_at = Some(Instant::now() + QUIET);
        self.look_back_by.get_or_insert(Instant::now() + REGULARLY);
        self.game_question = None;
        self.expects_until = None;
        self.unfinished = None;
        self.choice = None;
        self.correcting = None;
        self.claude_asked = None;
        if self.waiting.is_some() {
            let missed = format!("bez odpovědi: {}", self.question); // jen česky: záznam
            self.tools.db.record("souhlas", &missed);
        }
        self.make_way().await;
        // Až teď: odložené práci zůstává řeč jejího povelu.
        // Doplněná věta je od programu, řeč nemění.
        if !wordless {
            crate::reply::set(crate::reply::language(&text));
        }
        self.said.clear();
        self.asked = text.clone();
        self.by_claude = false;
        self.by_claude_code = false;
        self.router.forget_use();
        self.acted = false;
        self.seen = Some((attached.clone(), Instant::now()));
        let private = |said: &str, note: &str| Local::Private {
            said: said.into(),
            note: format!("({note})"),
            content: true,
        };
        match attached.wish(&text) {
            Wish::Open(link) => return self.act(vec![Action::OpenUrl(link)]),
            Wish::Copy => {
                let done = self.tools.copy(&attached.text);
                let said = match done {
                    Ok(()) => say!(
                        "Máte to ve schránce počítače.",
                        "It is on your computer clipboard."
                    ),
                    Err(e) => say!(
                        "Do schránky to nejde: {e:#}.",
                        "I cannot put it on the clipboard: {e:#}."
                    ),
                };
                return self.finish(&said);
            }
            Wish::Note => return self.act(vec![Action::Note(attached.text)]),
            wish @ (Wish::Save | Wish::Show) => {
                let said = self.save(&attached, wish == Wish::Show);
                return self.finish(&said);
            }
            Wish::Ask => {}
        }
        self.router.wake();
        self.hud.source(reply::Text::default());
        // Stejně jako u [`Event::Long`] níž, ať ukazatel nepřeskakuje mezi řečmi.
        self.hud.set(State::Working, READING.0);
        self.said.clear();
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        let queue = self.queue.clone();
        let (router, brain, tools) = (
            self.router.clone(),
            self.brain.clone(),
            Arc::clone(&self.tools),
        );
        let over_limit = self.spending.is_over(self.store.get().limit_mesicne);
        let talk = self.last_talk();
        self.turn = Some(crate::reply::spawn(async move {
            let _ = events.send(Event::Long(Chore::Text, READING));
            // Čtení přílohy soubory spotřebuje, graf z nich ale potřebuje buňky.
            let files = attached.files.clone();
            // „Zeptej se Clauda, co je to za kytku“ je samo svolením.
            let forced = guard::for_claude(&text);
            let asked = match &forced {
                Some(question) if question.is_empty() => attached.question().to_string(),
                Some(question) => question.clone(),
                None => text.clone(),
            };
            if let Err(e) = attached.prepare().await {
                crate::problem!("příloha z telefonu: {e:#}"; "attachment from the phone: {e:#}");
                let _ = events.send(Event::Refused {
                    shown: crate::reply::Text(
                        "přílohu se nepodařilo přečíst",
                        "the attachment could not be read",
                    )
                    .now(),
                    spoken: match what {
                        "odkaz" => crate::reply::Text(
                            "Tu stránku se mi nepodařilo přečíst. Můžu ji otevřít na počítači.",
                            "I could not read that page. I can open it on the computer.",
                        ),
                        "text" => crate::reply::Text(
                            "Ten text se mi nepodařilo přečíst.",
                            "I could not read that text.",
                        ),
                        _ => crate::reply::Text(
                            "Tohle přečíst neumím. Můžu to uložit nebo otevřít na počítači.",
                            "I cannot read this. I can save it or open it on the computer.",
                        ),
                    }
                    .now(),
                });
                return Ok(());
            }
            // Graf se kreslí tady, i když si uživatel řekl o Clauda: tabulku nedostane.
            let whole = Attached {
                files,
                ..attached.clone()
            };
            if let Some(done) =
                figures::on_figure(&tools, &text, &talk, Some(&whole), &events).await
            {
                for event in done {
                    let _ = events.send(event);
                }
                return Ok(());
            }
            if forced.is_none() {
                match attached.answer(&router, &asked).await {
                    Ok(said) => {
                        let said = format!("{said} {}", attached.partial).trim().to_string();
                        let note = format!("odpověděla jsem na {what} z telefonu"); // jen česky: poznámka do záznamu
                        let _ = events.send(Event::Local(private(&said, &note)));
                        return Ok(());
                    }
                    Err(why) => {
                        crate::note!("Předávám Claudovi: {why}"; "Handing over to Claude: {why}");
                        tools.db.record(db::HANDOFF, &format!("{why}: {text}"));
                    }
                }
            }
            let brain = match brain {
                Some(brain) if !over_limit => brain,
                brain => {
                    let _ = events.send(match brain {
                        Some(_) => Event::Refused {
                            shown: crate::reply::Text(
                                "měsíční limit útraty je vyčerpaný",
                                "the monthly spending limit is used up",
                            )
                            .now(),
                            spoken: crate::reply::Text(
                                "Sama na to nestačím a měsíční limit na Claude je vyčerpaný.",
                                "I cannot do this alone and the monthly limit for Claude is used up.",
                            )
                            .now(),
                        },
                        None => Event::Refused {
                            shown: crate::reply::Text(
                                "na tohle potřebuji Claude",
                                "I need Claude for this",
                            )
                            .now(),
                            spoken: crate::reply::Text(
                                "Sama na to nestačím a ke Claudovi nejsem připojená.",
                                "I cannot do this alone and I am not connected to Claude.",
                            )
                            .now(),
                        },
                    });
                    return Ok(());
                }
            };
            let scope = Scope::attachments();
            if forced.is_none() && !tools.is_granted(&scope) {
                let named = in_reply(what);
                let question = say!(
                    "Sama na to nestačím. Mám {named} ukázat Claudovi?",
                    "I cannot do this alone. Should I show {named} to Claude?"
                );
                let (answer, reply) = oneshot::channel();
                let _ = events.send(Event::Confirm {
                    shown: question.clone(),
                    note: question.clone(),
                    question,
                    detail: None,
                    firm: false,
                    about: vec![scope],
                    answer,
                });
                if !matches!(
                    tokio::time::timeout(CONFIRM_TIMEOUT, reply).await,
                    Ok(Ok(true))
                ) {
                    return Ok(());
                }
            }
            let _ = events.send(Event::AskingClaude("příloha z telefonu")); // jen česky: důvod předání
            let mut brain = queue.lock(&brain).await;
            brain.attached = Some(attached);
            brain.ask(&asked, &events).await
        }));
    }
}

const NO_PHONE: crate::reply::Text = crate::reply::Text(
    "Žádný telefon zatím neznám. Řekněte „spáruj telefon“ a ukážu vám kód.",
    "I do not know any phone yet. Say “pair the phone” and I will show you the code.",
);

/// Jméno přílohy z [`Attached::name`] v řeči odpovědi.
fn in_reply(what: &'static str) -> &'static str {
    let english = match what {
        "soubor" => "the file",
        "soubory" => "the files",
        "odkaz" => "the link",
        "text" => "the text",
        "fotku" => "the photo", // jen česky: jméno z Attached::name
        _ => "the photos",
    };
    crate::reply::Text(what, english).now()
}
