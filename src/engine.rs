//! Rozhoduje, co s rozpoznaným povelem: pamatuje si přepínače a čeká na potvrzení.

use std::time::{Duration, Instant};

use crate::{
    matcher::{Candidate, Intent, Match, find},
    profile::Profile,
};

pub const CONFIRM_WINDOW: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub action: usize,
    /// Stav přepínače po stisku.
    new_state: Option<bool>,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Stiskni klávesy a po úspěchu zavolej [`Engine::done`].
    Press(Plan),
    AlreadySet {
        action: usize,
        on: bool,
    },
    NeedsConfirmation {
        action: usize,
    },
    Cancelled,
    Unsure(Vec<Candidate>),
    Unknown,
}

pub struct Engine {
    pub profile: Profile,
    states: Vec<Option<bool>>,
    pending: Option<(Plan, Instant)>,
}

impl Engine {
    pub fn new(profile: Profile) -> Self {
        let states = profile.actions.iter().map(|a| a.toggle).collect();
        Self {
            profile,
            states,
            pending: None,
        }
    }

    pub fn handle(&mut self, text: &str, now: Instant) -> Outcome {
        // Jakákoli jiná věta čekající akci zruší.
        if let Some((plan, asked)) = self.pending.take()
            && now.duration_since(asked) <= CONFIRM_WINDOW
        {
            if is_confirmation(text) {
                return Outcome::Press(plan);
            }
            // Anglický zápor [`find`] nezná, věta by šla dál k modelu.
            if crate::consent::is_english_refusal(text) {
                return Outcome::Cancelled;
            }
        }

        let (hit, force) = match find(&self.profile, text) {
            Match::Found { hit, force } => (hit, force),
            Match::Unsure(c) => return Outcome::Unsure(c),
            Match::Negated => return Outcome::Cancelled,
            Match::None => return Outcome::Unknown,
        };
        let action = hit.action;
        let wanted = match hit.intent {
            Intent::On => Some(true),
            Intent::Off => Some(false),
            Intent::Press => self.states[action].map(|s| !s),
        };
        if let Some(on) = wanted
            && self.states[action] == Some(on)
            && !force
        {
            return Outcome::AlreadySet { action, on };
        }
        let plan = Plan {
            action,
            new_state: wanted,
        };
        if self.profile.actions[action].confirm {
            self.pending = Some((plan, now));
            return Outcome::NeedsConfirmation { action };
        }
        Outcome::Press(plan)
    }

    /// Čeká nějaká akce na potvrzení?
    pub fn is_waiting(&self, now: Instant) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|(_, asked)| now.duration_since(*asked) <= CONFIRM_WINDOW)
    }

    /// Zruší čekající akci.
    pub fn cancel(&mut self) {
        self.pending = None;
    }

    /// Klávesy opravdu odešly. Bez toho by se stav rozešel s hrou.
    pub fn done(&mut self, plan: &Plan) {
        self.states[plan.action] = plan.new_state;
    }
}

pub fn is_confirmation(text: &str) -> bool {
    let words = crate::consent::words(text);
    !words.is_empty()
        // Přepis plete koncovky (potvrzuji/potvrzuje), „nepotvrzuji“ ale neprojde.
        && words.iter().all(|w| {
            matches!(w.as_str(), "ano" | "luno" | "souhlasim" | "souhlasi")
                || w.starts_with("potvrz")
                || w.starts_with("potvrd")
        })
        && words.iter().any(|w| w != "luno")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_is_confirmed_in_english() {
        for text in ["Yes.", "I confirm.", "Sure."] {
            assert!(is_confirmation(text), "{text}");
        }
        assert!(!is_confirmation("No."));
    }

    fn engine() -> Engine {
        Engine::new(
            Profile::parse(
                r#"
                [hra]
                nazev = "T"
                procesy = ["t.exe"]
                [[akce]]
                id = "senzor"
                klavesy = "S"
                typ = "prepinac"
                fraze = ["přepni senzor"]
                zapnout = ["zapni senzor"]
                vypnout = ["vypni senzor"]
                [[akce]]
                id = "katapult"
                klavesy = "LAlt+E"
                potvrdit = true
                fraze = ["katapultuj se"]
                "#,
            )
            .unwrap(),
        )
    }

    fn press(e: &mut Engine, text: &str, now: Instant) {
        match e.handle(text, now) {
            Outcome::Press(plan) => e.done(&plan),
            other => panic!("„{text}“ -> {other:?}"),
        }
    }

    #[test]
    fn toggle_is_not_pressed_twice() {
        let (mut e, now) = (engine(), Instant::now());
        assert!(matches!(
            e.handle("vypni senzor", now),
            Outcome::AlreadySet { on: false, .. }
        ));
        press(&mut e, "zapni senzor", now);
        assert!(matches!(
            e.handle("zapni senzor", now),
            Outcome::AlreadySet { on: true, .. }
        ));
        press(&mut e, "přepni senzor", now);
        press(&mut e, "zapni senzor", now);
    }

    #[test]
    fn again_resynchronises_state() {
        let (mut e, now) = (engine(), Instant::now());
        press(&mut e, "zapni senzor", now);
        press(&mut e, "zapni senzor znovu", now);
        assert!(matches!(
            e.handle("zapni senzor", now),
            Outcome::AlreadySet { on: true, .. }
        ));
    }

    #[test]
    fn failed_press_does_not_change_state() {
        let (mut e, now) = (engine(), Instant::now());
        assert!(matches!(e.handle("zapni senzor", now), Outcome::Press(_)));
        assert!(matches!(e.handle("zapni senzor", now), Outcome::Press(_)));
    }

    #[test]
    fn dangerous_action_waits_for_confirmation() {
        let (mut e, now) = (engine(), Instant::now());
        assert_eq!(e.handle("ano", now), Outcome::Unknown);

        assert!(matches!(
            e.handle("katapultuj se", now),
            Outcome::NeedsConfirmation { .. }
        ));
        assert!(matches!(e.handle("Potvrzuji.", now), Outcome::Press(_)));
        assert_eq!(
            e.handle("ano", now),
            Outcome::Unknown,
            "potvrzení platí jednou"
        );

        e.handle("Katapultuise.", now);
        assert!(matches!(e.handle("Potvrzuje.", now), Outcome::Press(_)));
        e.handle("katapultuj se", now);
        assert!(!matches!(e.handle("nepotvrzuji", now), Outcome::Press(_)));

        e.handle("katapultuj se", now);
        assert_eq!(e.handle("ne", now), Outcome::Cancelled);
        assert_eq!(e.handle("ano", now), Outcome::Unknown);

        e.handle("katapultuj se", now);
        assert_eq!(
            e.handle("ano", now + Duration::from_secs(9)),
            Outcome::Unknown
        );

        for no in ["No.", "Cancel."] {
            e.handle("katapultuj se", now);
            assert_eq!(e.handle(no, now), Outcome::Cancelled, "{no}");
            assert_eq!(e.handle("ano", now), Outcome::Unknown);
            assert_eq!(e.handle(no, now), Outcome::Unknown, "bez otázky");
        }

        // opakovaný povel není potvrzení
        e.handle("katapultuj se", now);
        assert!(matches!(
            e.handle("katapultuj se", now),
            Outcome::NeedsConfirmation { .. }
        ));
    }
}
