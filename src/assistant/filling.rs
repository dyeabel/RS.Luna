//! Krátký formulář v rozhovoru: kdy se otevře, čím se vyplní a co po odeslání udělá.

use super::*;
use crate::{
    agenda,
    brain::FormReply,
    clock::DAY,
    form::{Form, Heard, SECRET, Value},
    local::About,
    when::Repeat,
};

const OPENED: crate::reply::Text = crate::reply::Text(
    "Vyplňte mi to v okně, nebo mi to řekněte.",
    "Fill it in for me in the window, or tell me.",
);
const UNDONE: crate::reply::Text = crate::reply::Text(
    "Formulář jsem zavřela, nic jsem neudělala.",
    "I closed the form and did nothing.",
);
const DROPPED: crate::reply::Text =
    crate::reply::Text("Dobře, nechám to být.", "All right, I will leave it.");
const WAITS: crate::reply::Text = crate::reply::Text(
    "Údaje mám. Řekněte „pokračuj“.",
    "I have the details. Say “continue”.",
);
/// Po této době se formulář zavře.
const LASTS: Duration = Duration::from_secs(600);
/// Jak dlouho se čeká, až místní model větu přiřadí k polím.
const MODEL_WAIT: Duration = Duration::from_secs(10);

/// Co uživatel udělal s formulářem v okně. `id` je [`Form::id`].
pub enum FormInput {
    Set { id: u64, key: String, raw: String },
    Submit(u64),
    Close(u64),
}

/// Kdo na vyplnění čeká.
enum Then {
    Local(About),
    Claude {
        answer: oneshot::Sender<FormReply>,
        /// Ptá se běžící úkol.
        errand: bool,
    },
}

/// Otevřený formulář, najednou nejvýš jeden.
pub(super) struct Open {
    form: Form,
    then: Then,
    since: tokio::time::Instant,
}

/// Akce z vyplněného formuláře, stejná jako z věty.
fn action_of(about: About, form: &Form) -> Option<Action> {
    let value = |key: &str| {
        let field = form.fields.iter().find(|f| f.key == key)?;
        field.value.as_ref()
    };
    let text = |key: &str| match value(key) {
        Some(Value::Text(text)) => Some(text.clone()),
        _ => None,
    };
    let when = |key: &str| match value(key) {
        Some(Value::When { at, timed, length }) => Some((*at, *timed, *length)),
        _ => None,
    };
    Some(match about {
        About::Event => {
            let (start, timed, said) = when("kdy")?;
            // Vyplněná délka platí před tou z času. Bez hodiny je to celý den a „Délka
            // v minutách“ se, stejně jako u věty, nebere.
            let length = match value("delka") {
                Some(Value::Number(minutes)) if timed && *minutes >= 1.0 => {
                    (*minutes as i64).saturating_mul(60)
                }
                _ => said.unwrap_or(if timed { 3600 } else { DAY }),
            };
            Action::Calendar(agenda::Ask::Add(crate::ics::Event {
                nazev: text("nazev")?,
                zacatek: start,
                konec: start.saturating_add(length),
                cely_den: !timed,
                misto: text("misto").unwrap_or_default(),
                ..crate::ics::Event::default()
            }))
        }
        About::Reminder => {
            let (at, ..) = when("kdy")?;
            Action::Remind {
                at,
                text: text("co")?,
                repeat: Repeat::Jednou,
                home: false,
            }
        }
        About::Task => {
            // Čárka v názvu by z jeho konce udělala vlastnost.
            let mut parts = vec![text("nazev")?.replace(',', " ")];
            if let Some((at, ..)) = when("termin") {
                let (day, today) = (Now::from_stamp(at), Now::local());
                // Bez roku se čte nejbližší takový den.
                let next = today.year + u16::from((day.month, day.day) < (today.month, today.day));
                // Rozbor úkolu zná jen české měsíce.
                let mut said = reply::within(Lang::Cs, || day.day_and_month());
                if day.year != next {
                    said += &format!(" {}", day.year);
                }
                parts.push(said);
            }
            if matches!(value("dulezity"), Some(Value::Yes(true))) {
                parts.push("důležité".into()); // jen česky: slovo pro rozbor úkolu
            }
            Action::AddTask(parts.join(", "))
        }
    })
}

impl Assistant {
    /// Formulář z věty. Telefon ho neukáže, tak se zeptá větou.
    pub(super) fn start_form(
        &mut self,
        form: Form,
        about: About,
        question: &str,
        sentence: String,
    ) {
        if self.phone.is_some() {
            return self.ask_when(question, sentence);
        }
        self.open_form(form, Then::Local(about));
        self.finish(OPENED.now());
    }

    /// Formulář, na který čeká Claude. `false`: tady ho ukázat nejde.
    pub(super) fn claude_form(
        &mut self,
        form: Form,
        answer: oneshot::Sender<FormReply>,
        errand: bool,
    ) -> bool {
        if self.phone.is_some() {
            let _ = answer.send(FormReply::InWords);
            return false;
        }
        self.open_form(form, Then::Claude { answer, errand });
        true
    }

    /// Nový formulář nahradí starý; Claude se na údaje starého doptá větou.
    fn open_form(&mut self, form: Form, then: Then) {
        self.leave_form();
        self.form = Some(Open {
            form,
            then,
            since: tokio::time::Instant::now(),
        });
        self.show_form("");
        self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
        if let Some(show) = &self.show_window {
            show();
        }
    }

    fn show_form(&self, note: &str) {
        let form = self.form.as_ref().map(|o| (o.form.clone(), note.into()));
        self.feed.set_form(form);
    }

    /// Zavře bez hlášení.
    pub(super) fn close_form(&mut self) {
        if self.form.take().is_some() {
            self.feed.set_form(None);
            self.form_answered();
        }
    }

    /// Formulář musí pryč, i když ho uživatel nezavřel: rozhovor odchází jinam nebo ho
    /// střídá jiný. Claude se na údaje doptá větou.
    pub(super) fn leave_form(&mut self) {
        let Some(open) = self.form.take() else { return };
        self.feed.set_form(None);
        self.form_answered();
        if let Then::Claude { answer, .. } = open.then {
            let _ = answer.send(FormReply::InWords);
        }
    }

    pub(super) fn close_errand_form(&mut self) {
        let errands = |o: &Open| matches!(o.then, Then::Claude { errand: true, .. });
        if self.form.as_ref().is_some_and(errands) {
            self.close_form();
        }
    }

    pub(super) fn tell_form_closed(&mut self) {
        self.tools.db.record("Luna", UNDONE.now());
        self.say(UNDONE.now());
        self.hud.set(State::Done, UNDONE.now());
    }

    /// Zavře formulář, na který už nikdo nečeká, a ten, který vypršel.
    pub(super) fn expire_form(&mut self) {
        let Some(open) = &self.form else { return };
        if matches!(&open.then, Then::Claude { answer, .. } if answer.is_closed()) {
            return self.close_form();
        }
        if open.since.elapsed() >= LASTS || open.form.is_over() {
            self.close_form();
            self.tell_form_closed();
        }
    }

    /// Je ve větě pro formulář tajný údaj? Taková se nesmí zapsat do záznamu.
    pub(super) fn is_form_secret(&self, text: &str) -> bool {
        let open = self.form.as_ref().filter(|_| self.waiting.is_none());
        open.is_some_and(|o| o.form.clone().hear(text, Now::local()) == Heard::Secret)
    }

    pub(super) fn refuse_secret(&mut self) {
        self.show_form(SECRET.now());
        self.say(SECRET.now());
        self.hud.set(State::Done, SECRET.now());
    }

    /// Patří věta formuláři? Jiný povel a otázka jdou obvyklou cestou. `dialog`: je to i
    /// odpověď na otázku zavírané aplikace.
    pub(super) async fn form_hears(
        &mut self,
        text: &str,
        dialog: bool,
        spoken: Option<Spoken>,
        started: Instant,
    ) -> bool {
        let Some(open) = &self.form else { return false };
        let mut form = open.form.clone();
        // Otázka, která zazněla až po formuláři, má na „zruš to“ přednost.
        let since = open.since;
        let asked = dialog && self.tools.asking_since(since.into_std()).is_some();
        let newer = asked || self.offer_takes(text, since);
        let now = Now::local();
        let known = local::find(text, &self.tools).is_some();
        let looks = guard::is_command(text) || guard::is_question(text);
        // „Kdy zítra v deset“ a „název zavolat mámě“ jako otázka a povel jen vypadají.
        let named =
            !known && looks && !text.trim_end().ends_with('?') && form.leads_with_field(text);
        let heard = if named {
            form.hear(text, now)
        } else if known || looks {
            // Z povelu se bere jen odeslání a zavření, jinak by čas z něj vyplnil pole.
            match form.hear(text, now) {
                heard @ (Heard::Submit | Heard::Close) => heard,
                _ => Heard::Nothing,
            }
        } else {
            // shortcut: hlavní smyčka na model čeká; kdyby to vadilo, pustit ho na pozadí.
            let heard = form.hear_with(&self.router, text, now);
            let waited = tokio::time::timeout(MODEL_WAIT, heard).await;
            waited.unwrap_or(Heard::Nothing)
        };
        match heard {
            // Údaj, který se nedá přečíst, patří formuláři dál, jinak by ho nová věta zahodila.
            Heard::Nothing => {
                let why = (!known && (named || !looks))
                    .then(|| form.refusal(text, looks, now))
                    .flatten();
                let Some(why) = why else { return false };
                self.show_form(&why);
                self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
                self.say(&why);
                self.hud.set(State::Done, &why);
            }
            Heard::Submit | Heard::Close if newer => return false,
            // Odpověď na otázku úkolu patří úkolu, i když v ní je čas.
            Heard::Filled(_)
                if self.errand.as_ref().is_some_and(errand::Errand::is_asking)
                    && !form.leads_with_field(text) =>
            {
                return false;
            }
            Heard::Secret => self.refuse_secret(),
            Heard::Filled(names) => {
                if let Some(open) = &mut self.form {
                    open.form = form;
                }
                self.show_form("");
                self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
                let said = crate::say!("Mám: {}.", "I have: {}.", names.join(", "));
                self.hud.set(State::Done, &said);
            }
            Heard::Submit => self.submit_form(spoken, started, text.into()).await,
            Heard::Close => {
                self.asked = text.into();
                self.drop_form();
            }
        }
        true
    }

    pub(super) async fn on_form(&mut self, input: FormInput) {
        let shown = self.form.as_ref().map(|o| o.form.id);
        match input {
            FormInput::Set { id, key, raw } if shown == Some(id) => {
                let Some(open) = &mut self.form else { return };
                let note = match open.form.set(&key, &raw, Now::local()) {
                    Ok(()) => String::new(),
                    Err(e) => format!("{e:#}"),
                };
                self.show_form(&note);
            }
            FormInput::Submit(id) if shown == Some(id) => {
                self.submit_form(None, Instant::now(), String::new()).await;
            }
            FormInput::Close(id) if shown == Some(id) => self.drop_form(),
            // Tlačítko u formuláře, který už neplatí.
            _ => {}
        }
    }

    async fn submit_form(&mut self, spoken: Option<Spoken>, started: Instant, said: String) {
        let Some(open) = &self.form else { return };
        let mut missing = open.form.missing();
        // Připomínka se bez hodiny nemá kdy ozvat, i věta se na ni ptá.
        let day_only = |f: &crate::form::Field| {
            f.key == "kdy" && matches!(f.value, Some(Value::When { timed: false, .. }))
        };
        if matches!(open.then, Then::Local(About::Reminder)) {
            let fields = open.form.fields.iter().filter(|f| day_only(f));
            missing.extend(fields.map(|f| f.name.as_str()));
        }
        if !missing.is_empty() {
            let missing = crate::say!("Ještě chybí: {}.", "Still missing: {}.", missing.join(", "));
            self.show_form(&missing);
            self.say(&missing);
            return self.hud.set(State::Done, &missing);
        }
        let Some(open) = self.form.take() else { return };
        self.feed.set_form(None);
        self.expects_until = None;
        match open.then {
            Then::Local(about) => {
                let Some(action) = action_of(about, &open.form) else {
                    return self.tell_form_closed();
                };
                self.start_anew(spoken, started).await;
                self.pause_errand();
                self.correcting = None;
                self.asked = match said.is_empty() {
                    true => open.form.title.clone(),
                    false => said,
                };
                self.perform(Local::Do(action)).await;
            }
            Then::Claude { answer, errand } => {
                self.form_answered();
                // Úkol mezitím mohl pozastavit jiný povel, dál ho pustí až „pokračuj“.
                let waits = errand && !self.errand.as_ref().is_some_and(|e| e.is_running());
                if waits {
                    self.say(WAITS.now());
                }
                self.hud.set(
                    State::Done,
                    if waits {
                        WAITS.now()
                    } else {
                        crate::reply::Text("Pokračuji", "Continuing").now()
                    },
                );
                let _ = answer.send(FormReply::Filled(open.form));
            }
        }
    }

    /// Uživatel formulář zavřel.
    fn drop_form(&mut self) {
        let Some(open) = self.form.take() else { return };
        self.feed.set_form(None);
        self.form_answered();
        match open.then {
            Then::Local(_) => self.finish(DROPPED.now()),
            Then::Claude { answer, .. } => {
                self.hud.set(State::Done, DROPPED.now());
                let _ = answer.send(FormReply::Closed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::{self, Field};

    #[test]
    fn a_date_of_a_task_form_stays_czech_in_english() {
        let field = |key: &str, kind| Field {
            key: key.into(),
            name: key.into(),
            kind,
            required: false,
            value: None,
        };
        let mut form = Form::new(
            "Task",
            vec![
                field("nazev", form::Kind::Text),
                field("termin", form::Kind::When),
            ],
        )
        .unwrap();
        let now = Now::local();
        form.set("nazev", "koš", now).unwrap();
        form.set("termin", "zítra", now).unwrap();
        let cs = action_of(About::Task, &form);
        let en = reply::within(Lang::En, || action_of(About::Task, &form));
        assert_eq!(en, cs);
    }
}
