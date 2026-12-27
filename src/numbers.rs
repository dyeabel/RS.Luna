//! Čísla u prvků okna: co jde použít, dostane štítek a stačí říct jeho číslo.

use crate::screen::{Kind, View, is_private_field, is_vault};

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
                && !is_private_field(e)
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
}
