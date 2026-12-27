//! Fotky, soubory, texty a odkazy z telefonu a povely, které mají něco otevřít v něm.

use super::*;
use crate::{attached::Wish, on_phone};

/// Jak dlouho se jde ptát dál na poslední přílohu.
const REMEMBERED: Duration = Duration::from_secs(10 * 60);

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
        (asks && at.elapsed() < REMEMBERED && self.waiting.is_none()).then(|| attached.clone())
    }

    /// Pošle do telefonu poslední nakreslený obrázek.
    pub(super) fn picture_to_phone(&mut self, text: &str) -> bool {
        let last = self.history.last();
        let just_drawn = last.is_some_and(|e| e.answer.contains("obrázek"));
        if !crate::drawing::wants_on_phone(text, just_drawn) {
            return false;
        }
        self.asked = text.to_string();
        self.hud.source("místně");
        self.router.count(false);
        let drawn = self.tools.drawn.lock().unwrap().clone();
        let picture = drawn.and_then(|d| Some((d.prompt.czech, d.picture?)));
        let Some((what, picture)) = picture else {
            self.finish("Od spuštění jsem ještě nic nenakreslila.");
            return true;
        };
        let sent = match &self.phone {
            Some(phone) if phone.shows_pictures() => {
                phone.picture(&what, &picture);
                true
            }
            _ => self.phones.picture(&what, &picture),
        };
        self.finish(match sent {
            true => "Obrázek je v telefonu, najdete ho v rozhovoru.",
            false => {
                "Telefon s aplikací, která umí obrázky, se mi ještě neozval. \
                 Otevřete ji a řekněte mi to znovu."
            }
        });
        true
    }

    /// Otevře v telefonu, co v něm uživatel otevřít chtěl.
    pub(super) fn open_on_phone(&mut self, text: &str) -> bool {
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
        self.hud.source("místně");
        let Some(phone) = self.phone.clone() else {
            self.finish("V telefonu něco otevřu, jen když mi to řeknete přímo z něj.");
            return true;
        };
        self.router.count(false);
        // Telefon hned přepne jinam a další zprávy by si přečetl až po návratu.
        self.finish(&open.said());
        self.tools.undo.begin();
        self.tools
            .undo
            .push(Step::Never("co se otevřelo v telefonu, zavřete tam"));
        if !phone.open(&open) {
            self.fail("telefon není připojený");
        }
        true
    }

    /// Uloží přílohu do stažených souborů a na přání ji otevře. Vrátí, co na to říct.
    fn save(&self, attached: &Attached, open: bool) -> String {
        let day = Now::local().date().replace(' ', "");
        let photos = attached
            .photos
            .iter()
            .map(|p| (format!("Fotka {day}.jpg"), p));
        let files = attached.files.iter().map(|f| (f.name.clone(), &f.data));
        for (name, data) in photos.chain(files) {
            let path = match self.tools.save(&name, data) {
                Ok(path) => path,
                Err(e) => return format!("Uložit to nejde: {e:#}."),
            };
            if open && !crate::places::is_safe_file(&path) {
                return "Uložila jsem to do stažených souborů, ale tenhle druh sama neotevírám."
                    .into();
            }
            if open && let Err(e) = self.tools.open_place(&path) {
                return format!(
                    "Uložila jsem to do stažených souborů, ale otevřít to nejde: {e:#}."
                );
            }
        }
        match open {
            true => "Mám to uložené ve stažených souborech a otevírám to.".into(),
            false => "Máte to ve stažených souborech.".into(),
        }
    }

    /// Věta s přílohou. Odpovídá místní model, Claude jen po svolení.
    pub(super) async fn hear_with(&mut self, text: String, mut attached: Attached) {
        self.tools.next_sentence();
        let what = attached.name();
        if !self.store.is_anonymous() {
            println!("Telefon: {text} (+ {what})");
        }
        self.feed.push(Kind::Phone, &format!("{text} (+ {what})"));
        // Obsah do záznamu nepatří.
        self.tools
            .db
            .record("uživatel", &format!("{text} (+ {what})"));
        self.look_back_at = Some(Instant::now() + QUIET);
        self.look_back_by.get_or_insert(Instant::now() + REGULARLY);
        self.game_question = None;
        self.expects_until = None;
        self.unfinished = None;
        self.choice = None;
        self.correcting = None;
        self.claude_asked = None;
        if self.waiting.is_some() {
            let missed = format!("bez odpovědi: {}", self.question);
            self.tools.db.record("souhlas", &missed);
        }
        self.make_way().await;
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
        };
        match attached.wish(&text) {
            Wish::Open(link) => return self.act(vec![Action::OpenUrl(link)]),
            Wish::Copy => {
                let done = self.tools.copy(&attached.text);
                let said = match done {
                    Ok(()) => "Máte to ve schránce počítače.".to_string(),
                    Err(e) => format!("Do schránky to nejde: {e:#}."),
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
        self.hud.source("");
        self.hud.set(State::Working, "Čtu si to");
        self.said.clear();
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        let (router, brain, tools) = (
            self.router.clone(),
            self.brain.clone(),
            Arc::clone(&self.tools),
        );
        let over_limit = self.spending.is_over(self.store.get().limit_mesicne);
        self.turn = Some(tokio::spawn(async move {
            let _ = events.send(Event::Long(Chore::Text, "Čtu si to".into()));
            // „Zeptej se Clauda, co je to za kytku“ je samo svolením.
            let forced = guard::for_claude(&text);
            let asked = match &forced {
                Some(question) if question.is_empty() => attached.question().to_string(),
                Some(question) => question.clone(),
                None => text.clone(),
            };
            if let Err(e) = attached.prepare().await {
                crate::problem!("příloha z telefonu: {e:#}");
                let _ = events.send(Event::Refused {
                    shown: "přílohu se nepodařilo přečíst",
                    spoken: match what {
                        "odkaz" => {
                            "Tu stránku se mi nepodařilo přečíst. Můžu ji otevřít na počítači."
                        }
                        "text" => "Ten text se mi nepodařilo přečíst.",
                        _ => "Tohle přečíst neumím. Můžu to uložit nebo otevřít na počítači.",
                    },
                });
                return Ok(());
            }
            if forced.is_none() {
                match attached.answer(&router, &asked).await {
                    Ok(said) => {
                        let said = format!("{said} {}", attached.partial).trim().to_string();
                        let note = format!("odpověděla jsem na {what} z telefonu");
                        let _ = events.send(Event::Local(private(&said, &note)));
                        return Ok(());
                    }
                    Err(why) => {
                        crate::note!("Předávám Claudovi: {why}");
                        tools.db.record(db::HANDOFF, &format!("{why}: {text}"));
                    }
                }
            }
            let brain = match brain {
                Some(brain) if !over_limit => brain,
                brain => {
                    let _ = events.send(match brain {
                        Some(_) => Event::Refused {
                            shown: "měsíční limit útraty je vyčerpaný",
                            spoken: "Sama na to nestačím a měsíční limit na Claude je vyčerpaný.",
                        },
                        None => Event::Refused {
                            shown: "na tohle potřebuji Claude",
                            spoken: "Sama na to nestačím a ke Claudovi nejsem připojená.",
                        },
                    });
                    return Ok(());
                }
            };
            let scope = Scope::attachments();
            if forced.is_none() && !tools.is_granted(&scope) {
                let question = format!("Sama na to nestačím. Mám {what} ukázat Claudovi?");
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
            let _ = events.send(Event::AskingClaude("příloha z telefonu"));
            let mut brain = brain.lock().await;
            brain.attached = Some(attached);
            brain.ask(&asked, &events).await
        }));
    }
}
