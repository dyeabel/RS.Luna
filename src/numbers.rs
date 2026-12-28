//! Čísla u prvků okna: co jde použít, dostane štítek a stačí říct jeho číslo.

use crate::{
    english, local,
    screen::{Kind, View, is_private_field, is_vault},
    tools::{Action, Target},
    when,
};

/// Trojciferná čísla by zakrývala okno a hůř se říkají.
const MOST: usize = 99;
/// Prvky s takhle blízkým horním okrajem jsou ještě v jedné řadě.
const ROW: u32 = 12;

/// Štítek jednoho prvku.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tag {
    pub number: usize,
    /// Pořadí prvku v pohledu.
    pub element: usize,
    /// Levý horní roh prvku v bodech obrazovky.
    pub at: (i32, i32),
}

/// Konec přetažení, jak ho uživatel řekl.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Number(usize),
    Name(String),
}

/// Co věta znamená, když jsou čísla vidět.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Click(usize),
    RightClick(usize),
    /// Aspoň jeden konec je číslo.
    Drag(End, End),
    Hide,
}

/// „Sedm“, „klikni pravým na sedm“, „přetáhni tři na Koš“. Platí jen celá věta, „sedm minut“
/// číslo štítku není.
pub fn said(text: &str) -> Option<Said> {
    crate::mixed::either(&ten_as_digits(text), read)
}

/// „Click ten“ by převod změnil na „klikni na ten“, a to je české ukazovací zájmeno. Desítka
/// na místě čísla za anglickým „click“ a „drag“ proto jde dál číslicí, uvnitř delšího jména
/// („Top Ten“) zůstává slovem.
fn ten_as_digits(text: &str) -> String {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let plain = english::plain(&raw);
    let drag = plain.iter().any(|w| w == "drag");
    // Je slovo na místě `i` celý cíl kliknutí nebo celý konec přetažení?
    let whole = |i: usize| {
        let mut before = plain[..i].iter().rev().map(String::as_str);
        let starts = match before.find(|w| !["the", "on", "button"].contains(w)) {
            Some("click" | "drag") => true,
            Some("to" | "onto") => drag,
            _ => false,
        };
        let after = ["to", "onto", "button", "please", "luna"];
        starts && plain.get(i + 1).is_none_or(|w| after.contains(&w.as_str()))
    };
    let words = raw.iter().enumerate();
    let words = words.map(|(i, &raw)| match plain[i] == "ten" && whole(i) {
        true => "10",
        false => raw,
    });
    words.collect::<Vec<_>>().join(" ")
}

fn read(text: &str) -> Option<Said> {
    match local::window::find(text) {
        Some(Action::HideNumbers) => Some(Said::Hide),
        Some(Action::RightClick(Some(Target::Named(name)))) => number(&name).map(Said::RightClick),
        Some(Action::Drag {
            from: Target::Named(from),
            to: Target::Named(to),
        }) => {
            let end = |name: String| number(&name).map_or(End::Name(name), End::Number);
            match (end(from), end(to)) {
                (End::Name(_), End::Name(_)) => None,
                (from, to) => Some(Said::Drag(from, to)),
            }
        }
        Some(_) => None,
        None => {
            let target = local::click_target(text);
            number(target.as_deref().unwrap_or(text)).map(Said::Click)
        }
    }
}

/// „Sedm“, „číslo dvacet jedna“, „number seven“
fn number(text: &str) -> Option<usize> {
    if let Some(number) = english_number(text) {
        return Some(number);
    }
    let words = local::command_words(text);
    let words = match &words[..] {
        [first, rest @ ..] if first == "cislo" => rest,
        all => all,
    };
    let (number, used) = when::number(words)?;
    (used == words.len()).then_some(number as usize)
}

/// Anglická číslovka. Čte se ze slov, jak zazněla: porovnávací podoba z „two“ udělá „tvo“.
fn english_number(text: &str) -> Option<usize> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let mut words = english::plain(&raw);
    words.retain(|w| !["please", "luna", "luno"].contains(&w.as_str()));
    if words.first().is_some_and(|w| w == "number") {
        words.remove(0);
    }
    // Samotné „ten“ je i české ukazovací zájmeno, desítka se řekne „number ten“.
    if words == ["ten"] && raw.len() == 1 {
        return None;
    }
    let (number, used) = english::number(&words)?;
    (used == words.len()).then_some(number as usize)
}

/// Štítky v pořadí čtení a jestli se na všechny prvky nedostalo.
pub fn pick(view: &View) -> (Vec<Tag>, bool) {
    if is_vault(&view.app) {
        return (Vec::new(), false);
    }
    let mut usable: Vec<_> = view
        .elements
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.visible
                && e.enabled
                && !matches!(e.kind, Kind::Text | Kind::Image | Kind::Slider)
                && !e.secret
                && !(e.kind.is_target(true) && is_private_field(e))
                && !is_vault(&e.name)
        })
        .map(|(element, e)| (element, e.corner))
        .collect();
    usable.sort_by_key(|(_, (_, y))| *y);
    let mut rest = &mut usable[..];
    while let Some((_, (_, top))) = rest.first().copied() {
        // Měří se od prvního prvku řady, jinak by se šikmé schody slily do jedné.
        let long = rest.partition_point(|(_, (_, y))| y.abs_diff(top) <= ROW);
        let (row, below) = rest.split_at_mut(long);
        row.sort_by_key(|(_, (x, _))| *x);
        rest = below;
    }
    let more = usable.len() > MOST;
    let tags = usable.into_iter().take(MOST).zip(1..);
    let tags = tags.map(|((element, at), number)| Tag {
        number,
        element,
        at,
    });
    (tags.collect(), more)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{Element, Kind};

    fn element(kind: Kind, name: &str, corner: (i32, i32)) -> Element {
        Element {
            kind,
            name: name.into(),
            visible: true,
            enabled: true,
            corner,
            ..Element::default()
        }
    }

    fn view(elements: Vec<Element>) -> View {
        View {
            window: 1,
            app: "editor".into(),
            elements,
            ..View::default()
        }
    }

    #[test]
    fn only_usable_elements_get_a_number() {
        use Kind::*;
        let named = |kind| element(kind, "Další", (10, 10));
        for kind in [Button, Link, Field, Check, Choice, Item, Tab] {
            assert_eq!(pick(&view(vec![named(kind)])).0.len(), 1, "{kind:?}");
        }
        // Účet, karta a kód jsou tajné jen v poli.
        for (kind, name) in [(Link, "Můj účet"), (Button, "Nová karta"), (Tab, "Code")] {
            let seen = view(vec![element(kind, name, (10, 10))]);
            assert_eq!(pick(&seen).0.len(), 1, "{name}");
        }
        let mut hidden = named(Button);
        hidden.visible = false;
        let mut disabled = named(Button);
        disabled.enabled = false;
        let mut password = named(Field);
        password.secret = true;
        let mut card = named(Field);
        card.value = "4111 1111 1111 1111".into();
        for useless in [
            named(Text),
            named(Image),
            named(Slider),
            hidden,
            disabled,
            password,
            card,
            element(Field, "Číslo karty", (10, 10)),
            element(Button, "Bitwarden", (10, 10)),
        ] {
            let seen = view(vec![useless, named(Link)]);
            let (tags, more) = pick(&seen);
            let numbered: Vec<_> = tags.iter().map(|t| (t.number, t.element)).collect();
            assert_eq!(numbered, [(1, 1)], "{:?}", seen.elements[0]);
            assert!(!more);
        }
        let mut vault = view(vec![named(Button)]);
        vault.app = "1password".into();
        assert_eq!(pick(&vault), (Vec::new(), false));
    }

    #[test]
    fn numbers_go_down_and_right() {
        let at = |corner| element(Kind::Button, "Další", corner);
        // Druhá řada, pak první řada zprava doleva a s rozdílem výšky 12 bodů.
        let (tags, more) = pick(&view(vec![
            at((5, 113)),
            at((300, 100)),
            at((-20, 112)),
            at((150, 106)),
        ]));
        let tag = |number, element, at| Tag {
            number,
            element,
            at,
        };
        assert_eq!(
            tags,
            [
                tag(1, 2, (-20, 112)),
                tag(2, 3, (150, 106)),
                tag(3, 1, (300, 100)),
                tag(4, 0, (5, 113)),
            ]
        );
        assert!(!more);

        // Od posledního k prvnímu, vynechat se mají ty dole.
        let many = |n: i32| view((0..n).rev().map(|i| at((0, i * 20))).collect());
        let (tags, more) = pick(&many(120));
        assert_eq!((tags.len(), more), (99, true));
        assert_eq!(tags[0], tag(1, 119, (0, 0)));
        assert_eq!(tags[98], tag(99, 21, (0, 98 * 20)));
        let (tags, more) = pick(&many(99));
        assert_eq!((tags.len(), more), (99, false));
        assert_eq!(pick(&view(Vec::new())), (Vec::new(), false));
    }

    #[test]
    fn spoken_numbers_pick_a_label() {
        use End::{Name, Number};
        let name = |n: &str| Name(n.into());
        for (text, wanted) in [
            ("sedm", Said::Click(7)),
            ("Sedm.", Said::Click(7)),
            ("číslo sedm", Said::Click(7)),
            ("klikni na sedm", Said::Click(7)),
            ("klikni na číslo 7", Said::Click(7)),
            ("čtyřicet", Said::Click(40)),
            ("dvacet jedna", Said::Click(21)),
            ("klikni na dvacet jedna", Said::Click(21)),
            ("sedmdesát", Said::Click(70)),
            ("osmdesát pět", Said::Click(85)),
            ("devadesát devět", Said::Click(99)),
            ("klikni pravým na sedm", Said::RightClick(7)),
            ("přetáhni tři na sedm", Said::Drag(Number(3), Number(7))),
            ("přetáhni tři na Koš", Said::Drag(Number(3), name("Koš"))),
            (
                "přetáhni Obrázek na číslo sedm",
                Said::Drag(name("Obrázek"), Number(7)),
            ),
            ("schovej čísla", Said::Hide),
        ] {
            assert_eq!(said(text), Some(wanted), "{text}");
        }
        for text in [
            "přetáhni Obrázek na Koš",
            "sedm minut",
            "nastav hlasitost na sedm",
            "v sedm",
            "klikni na 7 dní",
            "klikni na Další",
            "klikni pravým",
            "klikni na sedm a ztlum zvuk",
            "číslo",
            "ukaž čísla",
            "ne",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    #[test]
    fn numbers_are_said_in_english() {
        for (text, expected) in [
            ("seven", Said::Click(7)),
            ("number seven", Said::Click(7)),
            ("click seven", Said::Click(7)),
            ("click number seven", Said::Click(7)),
            ("Twenty one.", Said::Click(21)),
            ("right click seven", Said::RightClick(7)),
            (
                "drag three to seven",
                Said::Drag(End::Number(3), End::Number(7)),
            ),
            ("hide numbers", Said::Hide),
            // Převod by z „ten“ udělal český zájmeno a desítka by se ztratila.
            ("click ten", Said::Click(10)),
            ("Click ten.", Said::Click(10)),
            ("right click ten", Said::RightClick(10)),
            (
                "drag ten to seven",
                Said::Drag(End::Number(10), End::Number(7)),
            ),
            (
                "drag seven to ten",
                Said::Drag(End::Number(7), End::Number(10)),
            ),
            ("click on the ten", Said::Click(10)),
            ("click ten please", Said::Click(10)),
            ("seventy two", Said::Click(72)),
            ("click eighty", Said::Click(80)),
            ("ninety nine", Said::Click(99)),
        ] {
            assert_eq!(said(text), Some(expected), "{text}");
        }
        // „Ten“ uvnitř delšího jména zůstává slovem.
        match said("drag three to Top Ten") {
            Some(Said::Drag(End::Number(3), End::Name(name))) => {
                assert_eq!(name.to_lowercase(), "top ten");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(said("click Top Ten"), None);
        // Samotné „ten“ je i české ukazovací zájmeno.
        for text in ["seven minutes", "ten", "don't click seven", "klikni na ten"] {
            assert_eq!(said(text), None, "{text}");
        }
    }
}
