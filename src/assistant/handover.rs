//! Přechod rozhovoru mezi počítačem a telefonem.
//!
//! Paměť rozhovoru je společná, takže stačí ukázat ho na druhém místě a poslat tam i to, na
//! čem Luna zrovna pracuje. Otázka na svolení se nepřenáší: platí jen tam, kde zazněla.

use super::*;

// jen česky: poznámka v historii pro modely
pub(super) const INTERRUPTED: &str = "(uživatel mě přerušil)";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Place {
    Phone,
    Computer,
}

/// Chce uživatel pokračovat v rozhovoru jinde? „Pokračuj v telefonu“, „přesuň rozhovor na
/// počítač“, „continue on my phone“. Věta nesmí mluvit o ničem jiném.
pub(super) fn wanted(text: &str) -> Option<Place> {
    let words = normalize(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    const GO: &[&str] = &[
        "pokracuj",
        "pokracujte",
        "pokracujme",
        "pokracovat",
        "pokracujeme",
        "prejdi",
        "prejdeme",
        "prejdem",
        "prejit",
        "continue",
        "resume",
    ];
    /// Přesouvat a posílat jde i něco jiného, proto musí zaznít, že jde o rozhovor.
    const MOVE: &[&str] = &[
        "presun",
        "presunout",
        "presunme",
        "prenes",
        "prenest",
        "prepni",
        "prepnout",
        "posli",
        "poslat",
        "predej",
        "predat",
        "dej",
        "hod",
        "move",
        "send",
        "svitch",
    ];
    const TALK: &[&str] = &[
        "rozhovor",
        "rozhovoru",
        "konverzaci",
        "konverzace",
        "povidani",
        "odpoved",
        "odpovedi",
        "conversation",
        "chat",
        "talk",
    ];
    const PHONE: &[&str] = &["telefonu", "telefon", "mobilu", "mobil", "phone", "mobile"];
    const COMPUTER: &[&str] = &["pocitaci", "pocitac", "pocitace", "pc", "pecku", "computer"];
    const SMALL: &[&str] = &[
        "luno", "luna", "hej", "prosim", "te", "tak", "a", "ted", "budeme", "budu", "chci",
        "chtel", "chtela", "bich", "muzeme", "muzes", "pojd", "pojdme", "mi", "me", "nam", "to",
        "tom", "ten", "tenhle", "tento", "tuhle", "tu", "nas", "nasi", "si", "se", "s", "v", "ve",
        "na", "do", "u", "k", "mem", "muj", "svem", "dal", "radsi", "radeji", "in", "on", "to",
        "mi", "the", "this", "please", "our", "let", "us", "lets",
    ];
    let place = match (has(PHONE), has(COMPUTER)) {
        (true, false) => Place::Phone,
        (false, true) => Place::Computer,
        _ => return None,
    };
    let about = has(GO) || has(MOVE) && has(TALK);
    let known = |w: &String| {
        [GO, MOVE, TALK, PHONE, COMPUTER, SMALL]
            .iter()
            .any(|l| l.contains(&w.as_str()))
    };
    (about && words.iter().all(known)).then_some(place)
}

impl Assistant {
    /// Povel k přechodu. `false`: věta mluví o něčem jiném.
    pub(super) async fn moves_talk(&mut self, text: &str) -> bool {
        let Some(place) = wanted(text) else {
            return false;
        };
        self.tools.next_sentence();
        self.said_to_move(place, reply::language(text)).await;
        true
    }

    /// Uživatel si o přechod řekl, slovem nebo tlačítkem. `lang` je řeč vět o přechodu, řeč
    /// rozhovoru se nemění, práce odložená stranou si nechá svou.
    pub(super) async fn said_to_move(&mut self, place: Place, lang: Lang) {
        self.asked.clear();
        let from = self.phone.clone();
        match (place, from) {
            (Place::Phone, Some(_)) => reply::within(lang, || {
                self.finish(&say!("V telefonu už jsme.", "We are already on the phone."));
            }),
            (Place::Computer, None) => reply::within(lang, || {
                self.finish(&say!(
                    "U počítače už jsme.",
                    "We are already at the computer."
                ));
            }),
            (Place::Phone, None) => {
                let Some(line) = self.phones.nearest() else {
                    return reply::within(lang, || {
                        self.finish(&say!(
                            "Žádný telefon zatím neznám. Řekněte „spáruj telefon“ a ukážu vám kód.",
                            "I do not know any phone yet. Say “pair the phone” and I will show you the code."
                        ));
                    });
                };
                // Bez otevřené aplikace není rozhovor vidět, v telefonu počká.
                let told = reply::within(lang, || match line.is_open() {
                    true => say!("Pokračujeme v telefonu.", "We continue on the phone."),
                    false => say!(
                        "Rozhovor čeká v telefonu, stačí v něm otevřít Lunu.",
                        "The conversation is waiting on the phone, just open Luna there."
                    ),
                });
                self.hand_over(Some(line), Some(&told), lang).await;
            }
            (Place::Computer, Some(left)) => {
                reply::within(lang, || {
                    left.say(&say!(
                        "Pokračujeme u počítače.",
                        "We continue at the computer."
                    ));
                });
                self.hand_over(None, None, lang).await;
                if let Some(show) = &self.show_window {
                    show();
                }
            }
        }
    }

    /// Další slovo má jiné místo: ukáže tam rozhovor i to, co Luna zrovna dělá nebo říká.
    /// `told` zazní u počítače, ze kterého uživatel odchází, v řeči `lang`.
    pub(super) async fn hand_over(&mut self, to: Option<Line>, told: Option<&str>, lang: Lang) {
        let left = self.phone.clone();
        if left == to {
            return;
        }
        let lost = self.waiting.is_some();
        let answering =
            self.turn.is_some() && !lost && self.game_question.is_none() && !self.is_dictating();
        // Odpověď, kterou povel k přechodu přerušil, zazní na novém místě od začátku.
        let again = self
            .cut_short
            .take()
            .filter(|c| c.at.elapsed() < CONTINUE_WINDOW && !c.acted && !answering && !lost)
            .map(|c| c.question);
        if let Some(question) = &again {
            self.history
                .pop_if(|e| e.question == *question && e.answer.ends_with(INTERRUPTED));
        }
        for aside in &mut self.asides {
            if aside.phone == left {
                aside.phone.clone_from(&to);
            }
        }
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        if answering {
            self.expects_until = None;
            self.place(to);
        } else {
            self.switch_to(to).await;
        }
        if let Some(told) = told {
            reply::within(lang, || self.speak_here(told));
        }
        let live = match self.store.is_anonymous() {
            true => None,
            false => history::live(&self.tools.db).ok().flatten(),
        };
        // Po restartu Luna rozhovor zná jen ze záznamu.
        let known = answering || again.is_some() || !self.history.is_empty();
        if !known && let Some(talk) = live.and_then(|id| history::find(&self.tools.db, id).ok()) {
            self.reopen(&talk).await;
        } else if let Some(line) = &self.phone {
            self.show_talk(line, live, answering, again.as_deref());
        }
        match again {
            Some(question) => self.hear(&question).await,
            None if lost => reply::within(lang, || {
                self.finish(&say!(
                    "Na co jsem se ptala, už neplatí. Řekněte mi to prosím znovu.",
                    "What I asked about no longer applies. Please tell me again."
                ));
            }),
            None if answering => {}
            None => reply::within(lang, || {
                let place = if self.phone.is_some() {
                    say!("v telefonu", "on the phone")
                } else {
                    say!("u počítače", "at the computer")
                };
                // Ukazatel nesmí tvrdit nic jiného než hlas.
                let shown = told.map_or_else(
                    || say!("Pokračujeme {place}", "Continuing {place}"),
                    str::to_string,
                );
                self.hud.set(State::Done, shown.trim_end_matches('.'));
            }),
        }
    }

    /// Ukáže v telefonu rozhovor, který začal jinde.
    fn show_talk(&self, line: &Line, live: Option<i64>, answering: bool, again: Option<&str>) {
        match (live, self.tools.db.last_id()) {
            (Some(id), Ok(last)) => line.begin(Some((id, last))),
            // Co se neukládá, má Luna jen v paměti.
            _ => {
                line.begin(None);
                for e in &self.history {
                    line.heard(&e.question);
                    line.replay(&e.answer);
                }
                if let Some(question) = again {
                    line.heard(question);
                } else if answering {
                    line.heard(&self.asked);
                }
            }
        }
        if answering && !self.said.is_empty() {
            line.reply(self.said.trim_end(), &self.model_shown(), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_is_recognised_and_nothing_else() {
        for text in [
            "Pokračuj v telefonu.",
            "Luno, pokračujme na mobilu",
            "Přesuň ten rozhovor do telefonu",
            "Chci pokračovat v telefonu",
            "Pošli mi tu odpověď do mobilu",
            "Continue on my phone",
            "Switch this conversation to the phone",
        ] {
            assert_eq!(wanted(text), Some(Place::Phone), "{text}");
        }
        for text in [
            "Pokračuj na počítači",
            "Přepni rozhovor na počítač",
            "Přejdeme na PC",
            "Continue on the computer",
        ] {
            assert_eq!(wanted(text), Some(Place::Computer), "{text}");
        }
        for text in [
            "Pokračuj",
            "Pošli to do telefonu",
            "Pošli obrázek do telefonu",
            "Přepni telefon na tichý režim",
            "Pusť hudbu v telefonu",
            "Pokračuj v hudbě v telefonu",
            "Nepokračuj v telefonu",
            "Přesuň soubory z telefonu do počítače",
            "Přejdi na web o telefonu",
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
    }
}
