//! Diagram: postup, vazby a strom do obrázku PNG a do Mermaidu.

use ab_glyph::FontVec;
use anyhow::{Context, Result, bail};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};

use crate::chart;
use crate::hud::{draw_text, fit, load_font, rounded, width};
use crate::matcher::{is_negated, normalize};

const MAX_NODES: usize = 30;
/// Od kolika prvků se vazby kreslí na dvou kružnicích.
const TWO_CIRCLES: usize = 13;
const MAX_SIDE: f32 = 2400.0;
const BOX: (f32, f32) = (240.0, 110.0);
/// Mezera mezi prvky ve vrstvě a mezi vrstvami.
const GAP: (f32, f32) = (40.0, 70.0);
/// Rozestup oklik, kterými vedou spoje mimo sousední vrstvy.
const DETOUR: f32 = 24.0;
const MARGIN: f32 = 40.0;
const TITLE: f32 = 70.0;
const FILL: (u8, u8, u8) = (0xEE, 0xF3, 0xFC);
const BORDER: (u8, u8, u8) = (0x2F, 0x6F, 0xDE);
const TEXT: (u8, u8, u8) = (0x1F, 0x23, 0x28);

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Flow,
    Net,
    Tree,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub id: String,
    pub text: String,
    pub decision: bool,
}

#[derive(Debug, Clone)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Diagram {
    pub shape: Shape,
    pub title: String,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub wide: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct Input {
    /// flow je postup, net vazby, tree strom
    shape: Shape,
    /// Krátký nadpis
    #[serde(default)]
    title: String,
    nodes: Vec<NodeInput>,
    #[serde(default)]
    links: Vec<LinkInput>,
}

#[derive(Deserialize, JsonSchema)]
struct NodeInput {
    id: String,
    text: String,
    /// Rozhodnutí v postupu
    #[serde(default)]
    decision: bool,
}

#[derive(Deserialize, JsonSchema)]
struct LinkInput {
    /// id prvku
    from: String,
    /// id prvku
    to: String,
    #[serde(default)]
    text: String,
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Body obrázku před zmenšením.
type Point = (f32, f32);
/// Číslo spoje a vzdálenost jeho okliky od okraje prvků.
type Detour = (usize, f32);

/// Kde co leží.
struct Placed {
    boxes: Vec<Point>,
    detours: Vec<Detour>,
    size: Point,
    scale: f32,
}

impl Diagram {
    /// Diagram z volání `draw_diagram`. Chyba je odpověď pro Clauda.
    pub fn from_call(input: &Value) -> Result<Diagram> {
        let input: Input = serde_json::from_value(input.clone())
            .context(crate::say!("neplatné parametry", "invalid parameters"))?;
        if input.nodes.is_empty() {
            bail!(crate::say!(
                "Diagram nemá žádný prvek.",
                "The diagram has no element."
            ));
        }
        if input.nodes.len() > MAX_NODES {
            bail!(crate::say!(
                "Nejvýš {MAX_NODES} prvků, sluč je.",
                "At most {MAX_NODES} elements, merge them."
            ));
        }
        let mut nodes: Vec<Node> = Vec::new();
        for node in input.nodes {
            let text = one_line(&node.text);
            if text.is_empty() {
                bail!(crate::say!(
                    "Každý prvek musí mít text.",
                    "Every element must have a text."
                ));
            }
            if nodes.iter().any(|n| n.id == node.id) {
                bail!(crate::say!(
                    "Dva prvky mají stejné id „{}“.",
                    "Two elements have the same id “{}”.",
                    node.id
                ));
            }
            nodes.push(Node {
                id: node.id,
                text,
                decision: node.decision,
            });
        }
        let at = |id: &str| {
            let found = nodes.iter().position(|n| n.id == id);
            found.with_context(|| {
                crate::say!(
                    "Spoj vede na neznámé id „{id}“.",
                    "A link leads to the unknown id “{id}”."
                )
            })
        };
        let mut links = Vec::new();
        for link in input.links {
            links.push(Link {
                from: at(&link.from)?,
                to: at(&link.to)?,
                text: one_line(&link.text),
            });
        }
        if input.shape == Shape::Tree {
            check_tree(nodes.len(), &links)?;
        }
        Ok(Diagram {
            shape: input.shape,
            title: one_line(&input.title),
            nodes,
            links,
            wide: false,
        })
    }

    /// Obdélníky prvků v bodech obrázku.
    pub fn layout(&self) -> Vec<Rect> {
        let placed = self.placed();
        let s = placed.scale;
        let rect = |&(x, y): &(f32, f32)| Rect::from_xywh(x * s, y * s, BOX.0 * s, BOX.1 * s);
        placed.boxes.iter().filter_map(rect).collect()
    }

    /// Vrstva každého prvku: nejdelší cesta od začátku, spoje zpět se nepočítají.
    fn layers(&self) -> Vec<usize> {
        let count = self.nodes.len();
        let mut next = vec![Vec::new(); count];
        let mut entered = vec![false; count];
        for link in self.links.iter().filter(|l| l.from != l.to) {
            next[link.from].push(link.to);
            entered[link.to] = true;
        }
        // Do hloubky od prvků, do kterých nic nevede; obrácené pořadí dokončení je topologické.
        let mut state = vec![0u8; count];
        let mut order = Vec::new();
        let mut back = Vec::new();
        let starts = (0..count).filter(|i| !entered[*i]).chain(0..count);
        for start in starts {
            if state[start] != 0 {
                continue;
            }
            state[start] = 1;
            let mut stack = vec![(start, 0)];
            while let Some((node, at)) = stack.pop() {
                let Some(&to) = next[node].get(at) else {
                    state[node] = 2;
                    order.push(node);
                    continue;
                };
                stack.push((node, at + 1));
                match state[to] {
                    0 => {
                        state[to] = 1;
                        stack.push((to, 0));
                    }
                    1 => back.push((node, to)),
                    _ => {}
                }
            }
        }
        let mut layers = vec![0; count];
        for &node in order.iter().rev() {
            for &to in &next[node] {
                if !back.contains(&(node, to)) {
                    layers[to] = layers[to].max(layers[node] + 1);
                }
            }
        }
        layers
    }

    /// Levé horní rohy prvků po vrstvách a okliky spojů.
    fn layered(&self) -> (Vec<Point>, Vec<Detour>) {
        let layers = self.layers();
        let deepest = layers.iter().copied().max().unwrap_or(0);
        let mut rows: Vec<Vec<usize>> = vec![Vec::new(); deepest + 1];
        for (node, layer) in layers.iter().enumerate() {
            rows[*layer].push(node);
        }
        // Po vrstvě je krok napříč a podél vrstvy.
        let (across, along) = match self.wide {
            true => (BOX.0 + GAP.1, BOX.1 + GAP.0),
            false => (BOX.1 + GAP.1, BOX.0 + GAP.0),
        };
        let mut places = vec![0.0f32; self.nodes.len()];
        for (layer, row) in rows.iter_mut().enumerate() {
            let above = |node: usize| {
                let near = self.links.iter().filter_map(|l| match node {
                    n if l.to == n && layers[l.from] < layer => Some(places[l.from]),
                    n if l.from == n && layers[l.to] < layer => Some(places[l.to]),
                    _ => None,
                });
                let near: Vec<f32> = near.collect();
                match near.len() {
                    0 => 0.0,
                    n => near.iter().sum::<f32>() / n as f32,
                }
            };
            let mut sorted: Vec<(f32, usize)> = row.iter().map(|&n| (above(n), n)).collect();
            sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
            let half = (sorted.len() as f32 - 1.0) / 2.0;
            for (i, (_, node)) in sorted.into_iter().enumerate() {
                places[node] = (i as f32 - half) * along;
            }
        }
        let boxes = (0..self.nodes.len())
            .map(|n| {
                let depth = layers[n] as f32 * across;
                match self.wide {
                    true => (depth, places[n]),
                    false => (places[n], depth),
                }
            })
            .collect();
        let detours = self
            .links
            .iter()
            .enumerate()
            .filter(|(_, l)| l.from != l.to && layers[l.to] != layers[l.from] + 1)
            .enumerate()
            .map(|(nth, (link, _))| (link, DETOUR * (nth + 1) as f32))
            .collect();
        (boxes, detours)
    }

    /// Levé horní rohy prvků na jedné nebo dvou kružnicích.
    fn circles(&self) -> Vec<(f32, f32)> {
        let count = self.nodes.len();
        // Tahle vzdálenost středů stačí, aby se dva prvky nepřekryly.
        let apart = BOX.0.hypot(BOX.1) + 20.0;
        let radius = |n: usize| match n {
            0 | 1 => 0.0,
            n => apart / (2.0 * (std::f32::consts::PI / n as f32).sin()),
        };
        let degree = |n: usize| {
            let links = self.links.iter();
            links.filter(|l| l.from == n || l.to == n).count()
        };
        let mut order: Vec<usize> = (0..count).collect();
        let inner = match count < TWO_CIRCLES {
            true => 0,
            false => count / 3,
        };
        if inner > 0 {
            // Nejpropojenější patří doprostřed.
            order.sort_by_key(|&n| std::cmp::Reverse(degree(n)));
        }
        let (middle, outer) = order.split_at(inner);
        let far = match inner {
            0 => radius(count),
            _ => radius(outer.len()).max(radius(inner) + apart),
        };
        // Roztažení jen vzdaluje, překryv tím nevznikne.
        let (sx, sy) = match self.wide {
            true => (1.4, 1.0),
            false => (1.0, 1.4),
        };
        let mut boxes = vec![(0.0, 0.0); count];
        for (ring, r) in [(middle, radius(inner)), (outer, far)] {
            for (i, &node) in ring.iter().enumerate() {
                let turn = i as f32 / ring.len() as f32 * std::f32::consts::TAU;
                let angle = turn - std::f32::consts::FRAC_PI_2;
                boxes[node] = (r * angle.cos() * sx, r * angle.sin() * sy);
            }
        }
        boxes
    }

    fn placed(&self) -> Placed {
        let (mut boxes, detours) = match self.shape {
            Shape::Net => (self.circles(), Vec::new()),
            Shape::Flow | Shape::Tree => self.layered(),
        };
        let fold = |pick: fn(&(f32, f32)) -> f32, from: f32, best: fn(f32, f32) -> f32| {
            boxes.iter().map(pick).fold(from, best)
        };
        let left = fold(|b| b.0, f32::MAX, f32::min);
        let top = fold(|b| b.1, f32::MAX, f32::min);
        let right = fold(|b| b.0, f32::MIN, f32::max) + BOX.0;
        let bottom = fold(|b| b.1, f32::MIN, f32::max) + BOX.1;
        // Vedle oklik musí zbýt místo i na jejich popisek.
        let aside = detours.last().map_or(0.0, |d| d.1 + 100.0);
        let (mut w, mut h) = (right - left + 2.0 * MARGIN, bottom - top + 2.0 * MARGIN);
        match self.wide {
            true => h += aside,
            false => w += aside,
        }
        let head = match self.title.is_empty() {
            true => 0.0,
            false => TITLE,
        };
        h += head;
        // Užší diagram se vystředí, ať má nadpis kam.
        let shift = (600.0 - w).max(0.0) / 2.0;
        w = w.max(600.0);
        for b in &mut boxes {
            b.0 += MARGIN + shift - left;
            b.1 += MARGIN + head - top;
        }
        Placed {
            boxes,
            detours,
            size: (w, h),
            scale: (MAX_SIDE / w.max(h)).min(1.0),
        }
    }

    /// Nakreslí diagram do PNG.
    pub fn draw(&self) -> Result<Vec<u8>> {
        let placed = self.placed();
        let (w, h) = placed.size;
        let scale = placed.scale;
        let side = |v: f32| (v * scale).ceil().min(MAX_SIDE) as u32;
        let map = Pixmap::new(side(w), side(h));
        let mut map = map.context(crate::say!(
            "Obrázek diagramu nejde založit.",
            "The diagram picture cannot be created."
        ))?;
        map.fill(Color::WHITE);
        let mut sheet = Sheet {
            map,
            font: load_font().context(crate::say!(
                "Chybí písmo pro diagram.",
                "The font for the diagram is missing."
            ))?,
            scale,
        };
        if !self.title.is_empty() {
            sheet.text(&self.title, (w / 2.0, 52.0), 26.0, w - 2.0 * MARGIN);
        }
        let mut labels = Vec::new();
        for (i, link) in self.links.iter().enumerate() {
            if link.from == link.to {
                continue;
            }
            let points = self.route(i, &placed);
            sheet.line(&points);
            if self.shape != Shape::Net {
                sheet.arrow(points[points.len() - 2], points[points.len() - 1]);
            }
            if !link.text.is_empty() {
                labels.push((&link.text, self.label_at(i, &placed)));
            }
        }
        for (node, &(x, y)) in self.nodes.iter().zip(&placed.boxes) {
            sheet.node(node, x, y);
        }
        // Popisky až nakonec, ať je nic nepřekryje.
        for (text, at) in labels {
            sheet.label(text, at);
        }
        sheet.map.encode_png().context(crate::say!(
            "Diagram nejde uložit do PNG.",
            "The diagram cannot be saved as PNG."
        ))
    }

    /// Kam patří popisek spoje `i`, ať ho nepřekryje jiný a on nezakryje šipku.
    fn label_at(&self, i: usize, placed: &Placed) -> (f32, f32) {
        let points = self.route(i, placed);
        let part =
            |p: (f32, f32), q: (f32, f32), t: f32| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
        let detour = |n: usize| placed.detours.iter().find(|d| d.0 == n);
        match detour(i) {
            Some(&(_, off)) => {
                // Popisky svislých oklik vedle sebe by se překryly, každý je níž.
                let lower = match self.wide {
                    true => 0.0,
                    false => (off / DETOUR - 1.0) * 28.0,
                };
                let (x, y) = part(points[2], points[3], 0.5);
                (x, y + lower)
            }
            None if self.shape == Shape::Net => part(points[0], points[1], 0.5),
            None => {
                let (from, to) = (self.links[i].from, self.links[i].to);
                let others: Vec<usize> = (0..self.links.len())
                    .filter(|&n| n != i && self.links[n].to == to && self.links[n].from != to)
                    .collect();
                let straight = points[1] == points[2];
                // Poslední úsek je krátký a popisek by zakryl šipku, patří do ohybu. Vede-li ohybem
                // i jiná čára, má popisek svůj kus příčky blíž ke zdroji, bez příčky úsek pod ním.
                let (x, y) = match (others.is_empty(), straight) {
                    (true, _) => points[2],
                    (false, false) => part(points[1], points[2], 0.35),
                    (false, true) => part(points[0], points[1], 0.5),
                };
                // Na šířku šipka míří vodorovně, popisek je nad čarou. Na krátkém úseku pod
                // zdrojem ho čáry, které přicházejí jen shora, posunou pod ni.
                let below = straight
                    && !others.is_empty()
                    && others.iter().all(|&n| {
                        detour(n).is_none()
                            && placed.boxes[self.links[n].from].1 < placed.boxes[from].1
                    });
                match (self.wide, below) {
                    (true, false) => (x, y - 20.0),
                    (true, true) => (x, y + 20.0),
                    (false, _) => (x, y),
                }
            }
        }
    }

    /// Lomená čára spoje `i`. Postup a strom vedou mezerami mezi vrstvami, vazby přímo.
    fn route(&self, i: usize, placed: &Placed) -> Vec<(f32, f32)> {
        let link = &self.links[i];
        let (a, b) = (placed.boxes[link.from], placed.boxes[link.to]);
        if self.shape == Shape::Net {
            let center = |p: (f32, f32)| (p.0 + BOX.0 / 2.0, p.1 + BOX.1 / 2.0);
            let (from, to) = (center(a), center(b));
            return vec![self.edge(link.from, from, to), self.edge(link.to, to, from)];
        }
        // Počítá se jako na výšku, na šířku se osy jen prohodí.
        let flip = |(x, y): (f32, f32)| match self.wide {
            true => (y, x),
            false => (x, y),
        };
        let ((a, b), (w, h)) = ((flip(a), flip(b)), flip(BOX));
        let (from, to) = (a.0 + w / 2.0, b.0 + w / 2.0);
        let (out, into) = (a.1 + h + GAP.1 / 2.0, b.1 - GAP.1 / 2.0);
        let mut points = vec![(from, a.1 + h), (from, out)];
        if let Some(&(_, off)) = placed.detours.iter().find(|d| d.0 == i) {
            // Oklika jde vedle všech prvků.
            let last = placed.boxes.iter().map(|&p| flip(p).0);
            let side = last.fold(f32::MIN, f32::max) + w + off;
            points.extend([(side, out), (side, into)]);
        }
        points.extend([(to, into), (to, b.1)]);
        points.into_iter().map(flip).collect()
    }

    /// Kde spoj ze středu prvku `node` směrem k `to` protne jeho okraj.
    fn edge(&self, node: usize, from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let (x, y) = (dx.abs() / (BOX.0 / 2.0), dy.abs() / (BOX.1 / 2.0));
        let reach = match self.nodes[node].decision {
            true => x + y,
            false => x.max(y),
        };
        let part = if reach > 0.0 { 1.0 / reach } else { 0.0 };
        (from.0 + dx * part, from.1 + dy * part)
    }

    /// Postup a vazby v zápisu Mermaid. Jména prvků jsou vlastní, text z nich nic nepřidá.
    pub fn mermaid(&self) -> String {
        let clean = |text: &str| {
            text.chars()
                .map(|c| match c {
                    '"' => '\'',
                    '[' | '{' => '(',
                    ']' | '}' => ')',
                    '|' => '/',
                    '<' => '‹',
                    '>' => '›',
                    c => c,
                })
                .collect::<String>()
        };
        let way = if self.wide { "LR" } else { "TD" };
        let mut all = format!("flowchart {way}\n");
        for (i, node) in self.nodes.iter().enumerate() {
            let (open, close) = match node.decision {
                true => ('{', '}'),
                false => ('[', ']'),
            };
            let text = clean(&node.text);
            all += &format!("    n{}{open}\"{text}\"{close}\n", i + 1);
        }
        let arrow = match self.shape {
            Shape::Net => "---",
            Shape::Flow | Shape::Tree => "-->",
        };
        for link in &self.links {
            let label = match link.text.is_empty() {
                true => String::new(),
                false => format!("|\"{}\"|", clean(&link.text)),
            };
            let (from, to) = (link.from + 1, link.to + 1);
            all += &format!("    n{from} {arrow}{label} n{to}\n");
        }
        all
    }

    fn name(&self) -> &str {
        match self.title.is_empty() {
            true => "Diagram",
            false => &self.title,
        }
    }

    /// Věta k přečtení nahlas.
    pub fn spoken(&self) -> String {
        let n = self.nodes.len();
        let count = match crate::reply::current() {
            crate::reply::Lang::Cs => crate::week::count(n, "prvek", "prvky", "prvků"), // jen česky: český počet
            crate::reply::Lang::En => crate::reply::count(n, "element", "elements"),
        };
        format!("{}: {count}.", self.name())
    }

    /// Popis diagramu s prvky a spoji.
    pub fn described(&self) -> String {
        let (kind, verb) = match self.shape {
            Shape::Flow => (
                crate::reply::Text("Postup", "Process").now(),
                crate::reply::Text("vede na", "leads to").now(),
            ),
            Shape::Net => (
                crate::reply::Text("Vazby", "Relations").now(),
                crate::reply::Text("je spojeno s", "is connected to").now(),
            ),
            Shape::Tree => (
                crate::reply::Text("Strom", "Tree").now(),
                crate::reply::Text("má pod sebou", "has under it").now(),
            ),
        };
        let nodes: Vec<&str> = self.nodes.iter().map(|n| n.text.as_str()).collect();
        let head = crate::say!("{kind} {}", "{kind} {}", self.title);
        let mut all = crate::say!(
            "{}. Prvky: {}.",
            "{}. Elements: {}.",
            head.trim_end(),
            nodes.join(", ")
        );
        for link in &self.links {
            let (from, to) = (nodes[link.from], nodes[link.to]);
            let label = match link.text.is_empty() {
                true => String::new(),
                false => format!(" ({})", link.text),
            };
            all += &format!(" {from} {verb} {to}{label}.");
        }
        all
    }
}

/// Strom: každý nejvýš s jedním rodičem a bez cyklu.
fn check_tree(count: usize, links: &[Link]) -> Result<()> {
    let mut parent = vec![None; count];
    for link in links {
        if parent[link.to].replace(link.from).is_some() {
            bail!(crate::say!(
                "Ve stromu má každý prvek nejvýš jednoho rodiče.",
                "In a tree every element has at most one parent."
            ));
        }
    }
    for start in 0..count {
        let mut at = Some(start);
        for _ in 0..count {
            at = at.and_then(|n| parent[n]);
        }
        // Po tolika krocích nahoru zbývá někdo jen v kruhu.
        if at.is_some() {
            bail!(crate::say!(
                "Strom nesmí mít cyklus.",
                "A tree must not have a cycle."
            ));
        }
    }
    Ok(())
}

/// Slovo „diagram“ nebo „schéma“.
pub fn names(word: &str) -> bool {
    word.starts_with("diagram") || word.starts_with("schema")
}

/// Chce věta nový diagram?
pub fn wanted(text: &str) -> bool {
    const MORE: [&str; 3] = ["nacrtni", "navrhni", "znazorni"];
    let words = normalize(text);
    let Some(at) = words.iter().position(|w| names(w)) else {
        return false;
    };
    let starts = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    let ordered = starts(&chart::COMMAND) || starts(&MORE);
    // „Co ukazuje ten diagram na obrazovce?“ se ptá na to, co už je vidět, pokud nic nechce
    // vytvořit. „Ukaž mi schéma, jak vzniká snímek“ na nic hotového neukazuje.
    const THERE: [&str; 10] = [
        "co", "ten", "to", "tento", "toto", "tenhle", "tohle", "tom", "tomto", "tomhle",
    ];
    let looks = words[..at].iter().any(|w| THERE.contains(&w.as_str()))
        && crate::sight::wanted(text).is_some()
        && !starts(&MORE)
        && !starts(&["vitvor", "vikresli", "sestav", "priprav"]);
    // „Sloupcový diagram“ je graf, Claude ho tímhle nástrojem neumí.
    let graph = at > 0 && chart::kind_in(&words[at - 1..at]).is_some();
    // Za slovem „diagram“ je jeho téma, „zápis dítěte“ ani „upozornění“ nic neodkládá.
    let reminds = words
        .iter()
        .any(|w| ["pripomen", "pripomente", "upozorni", "upozornete"].contains(&w.as_str()));
    (at == 0 || ordered)
        && !looks
        && !graph
        && !reminds
        && !chart::later(text, &words[..at])
        && !is_negated(text)
}

/// Říká věta některé slovo z textu prvku, i v jiném pádě?
fn mentions(words: &[String], text: &str) -> bool {
    let node = normalize(text);
    node.iter().any(|part| {
        if part.len() < 4 {
            return node.len() == 1 && words.contains(part);
        }
        let stem = part.trim_end_matches(['a', 'e', 'i', 'o', 'u']);
        words.iter().any(|w| w.starts_with(stem))
    })
}

/// Je věta úpravou posledního diagramu? `just_shown`: řeč o něm byla naposledy.
pub fn may_change(text: &str, last: &Diagram, just_shown: bool) -> bool {
    crate::mixed::either(text, |said| changes(said, last, just_shown).then_some(())).is_some()
}

fn changes(text: &str, last: &Diagram, just_shown: bool) -> bool {
    // Celá slova po `normalize`, „vyměň“ je „vimen“. „Propojení“ ani „změny“ úpravou nejsou.
    const CHANGE: [&str; 30] = [
        "pridej",
        "pridejte",
        "pridat",
        "odeber",
        "odeberte",
        "odebrat",
        "odstran",
        "odstrante",
        "odstranit",
        "smaz",
        "smazte",
        "smazat",
        "prejmenuj",
        "prejmenujte",
        "prejmenovat",
        "zmen",
        "zmente",
        "zmenit",
        "spoj",
        "spojte",
        "spojit",
        "propoj",
        "propojte",
        "propojit",
        "rozpoj",
        "rozpojte",
        "rozpojit",
        "vimen",
        "vimente",
        "vimenit",
    ];
    // Tahle slovesa chtějí nový diagram, i když v jeho tématu je „spojit“.
    // Celá slova, „sestavu“ ani „vytvoření“ povelem nejsou.
    const NEW: [&str; 10] = [
        "nakresli",
        "nakreslete",
        "vitvor",
        "vitvorte",
        "sestav",
        "sestavte",
        "navrhni",
        "navrhnete",
        "nacrtni",
        "nacrtnete",
    ];
    // Neurčitek po slovese změny je jen název kroku („přidej krok vytvořit účet“).
    const TO_DRAW: [&str; 5] = [
        "nakreslit",
        "vitvorit",
        "sestavit",
        "navrhnout",
        "nacrtnout",
    ];
    const BETWEEN: [&str; 8] = [
        "mi", "nam", "prosim", "jeste", "jeden", "jedno", "novi", "nove",
    ];
    let words = normalize(text);
    let changes = words.iter().any(|w| CHANGE.contains(&w.as_str()));
    // „Udělej diagram“ je nový, „udělej v diagramu změnu“ ne.
    let made = words
        .iter()
        .skip_while(|w| !["udelej", "udelejte"].contains(&w.as_str()))
        .skip(1)
        .find(|w| !BETWEEN.contains(&w.as_str()))
        .is_some_and(|w| w == "diagram" || w == "schema");
    let asked = words
        .iter()
        .take_while(|w| !CHANGE.contains(&w.as_str()))
        .any(|w| TO_DRAW.contains(&w.as_str()));
    let new = made || asked || words.iter().any(|w| NEW.contains(&w.as_str()));
    if !changes
        || new
        || text.trim_end().ends_with('?')
        || words.len() > 25
        || chart::is_other_kind(&words)
        || crate::learned::lesson(text).is_some()
    {
        return false;
    }
    let to_it = || {
        words.iter().any(|w| w == "tam")
            || words.windows(2).any(|w| {
                matches!(
                    (w[0].as_str(), w[1].as_str()),
                    ("k", "tomu") | ("z", "toho")
                )
            })
            || last.nodes.iter().any(|n| mentions(&words, &n.text))
    };
    words.iter().any(|w| names(w)) || just_shown && to_it()
}

/// Plátno diagramu. Souřadnice jsou před zmenšením.
struct Sheet {
    map: Pixmap,
    font: FontVec,
    scale: f32,
}

impl Sheet {
    /// Text vystředěný na `at`, `at.1` je účaří.
    fn text(&mut self, text: &str, (x, y): (f32, f32), size: f32, room: f32) {
        let text = fit(&self.font, text, size, room);
        let x = x - width(&self.font, &text, size) / 2.0;
        let scale = self.scale;
        draw_text(
            &mut self.map,
            &self.font,
            &text,
            x,
            y,
            size,
            scale,
            TEXT,
            255,
        );
    }

    fn fill(&mut self, path: &Path, color: (u8, u8, u8)) {
        let at = Transform::from_scale(self.scale, self.scale);
        self.map
            .fill_path(path, &paint(color), FillRule::Winding, at, None);
    }

    fn stroke(&mut self, path: &Path) {
        let at = Transform::from_scale(self.scale, self.scale);
        let stroke = Stroke {
            width: 2.5,
            ..Stroke::default()
        };
        self.map
            .stroke_path(path, &paint(BORDER), &stroke, at, None);
    }

    fn line(&mut self, points: &[(f32, f32)]) {
        let mut path = PathBuilder::new();
        path.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            path.line_to(x, y);
        }
        if let Some(path) = path.finish() {
            self.stroke(&path);
        }
    }

    /// Hrot šipky v bodě `to`.
    fn arrow(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy);
        if length == 0.0 {
            return;
        }
        let (ux, uy) = (dx / length, dy / length);
        let (bx, by) = (to.0 - ux * 12.0, to.1 - uy * 12.0);
        let mut path = PathBuilder::new();
        path.move_to(to.0, to.1);
        path.line_to(bx - uy * 6.0, by + ux * 6.0);
        path.line_to(bx + uy * 6.0, by - ux * 6.0);
        path.close();
        if let Some(path) = path.finish() {
            self.fill(&path, BORDER);
        }
    }

    fn node(&mut self, node: &Node, x: f32, y: f32) {
        let (w, h) = BOX;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (shape, room) = match node.decision {
            true => {
                let mut path = PathBuilder::new();
                path.move_to(cx, y);
                path.line_to(x + w, cy);
                path.line_to(cx, y + h);
                path.line_to(x, cy);
                path.close();
                (path.finish(), w * 0.6)
            }
            false => (Some(rounded(x, y, w, h, 12.0)), w - 24.0),
        };
        if let Some(shape) = shape {
            self.fill(&shape, FILL);
            self.stroke(&shape);
        }
        let lines = self.wrap(&node.text, room);
        let top = cy - (lines.len() as f32 - 1.0) * 13.0 + 7.0;
        for (i, line) in lines.iter().enumerate() {
            self.text(line, (cx, top + i as f32 * 26.0), 16.0, room);
        }
    }

    /// Nejvýš tři řádky, co se nevejde, zkrátí [`fit`].
    fn wrap(&self, text: &str, room: f32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split(' ') {
            let full = lines.len() == 3;
            match lines.last_mut() {
                Some(line)
                    if full || width(&self.font, &format!("{line} {word}"), 16.0) <= room =>
                {
                    *line = format!("{line} {word}");
                }
                _ => lines.push(word.into()),
            }
        }
        lines
    }

    /// Popisek spoje na bílém podkladu.
    fn label(&mut self, text: &str, (x, y): (f32, f32)) {
        const ROOM: f32 = 180.0;
        let text = fit(&self.font, text, 13.0, ROOM);
        let w = width(&self.font, &text, 13.0) + 10.0;
        self.fill(
            &rounded(x - w / 2.0, y - 12.0, w, 24.0, 6.0),
            (255, 255, 255),
        );
        self.text(&text, (x, y + 6.0), 13.0, ROOM);
    }
}

fn paint((r, g, b): (u8, u8, u8)) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color_rgba8(r, g, b, 255);
    paint
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn input(shape: &str, nodes: &[(&str, &str)], links: &[(&str, &str)]) -> Value {
        let nodes: Vec<_> = nodes
            .iter()
            .map(|(id, text)| json!({"id": id, "text": text}))
            .collect();
        let links: Vec<_> = links
            .iter()
            .map(|(from, to)| json!({"from": from, "to": to}))
            .collect();
        json!({"shape": shape, "title": "Zkouška", "nodes": nodes, "links": links})
    }

    fn many(shape: &str, count: usize) -> Value {
        let ids: Vec<String> = (0..count).map(|i| i.to_string()).collect();
        let nodes: Vec<_> = ids.iter().map(|i| (i.as_str(), i.as_str())).collect();
        let links: Vec<_> = (1..count)
            .map(|i| (ids[(i - 1) / 3].as_str(), ids[i].as_str()))
            .collect();
        input(shape, &nodes, &links)
    }

    fn error(input: Value) -> String {
        Diagram::from_call(&input).unwrap_err().to_string()
    }

    #[test]
    fn content_is_checked() {
        assert_eq!(error(many("net", 31)), "Nejvýš 30 prvků, sluč je.");
        assert!(Diagram::from_call(&many("net", 30)).is_ok());
        let two = [("a", "A"), ("b", "B"), ("c", "C")];
        assert!(error(input("flow", &two, &[("a", "x")])).contains("„x“"));
        assert!(error(input("flow", &[("a", " ")], &[])).contains("text"));
        assert!(error(input("flow", &[("a", "A"), ("a", "B")], &[])).contains("id"));
        assert!(error(input("flow", &[], &[])).contains("prvek"));
        let cycle = [("a", "b"), ("b", "c"), ("c", "a")];
        assert!(error(input("tree", &two, &cycle)).contains("cyklus"));
        assert!(error(input("tree", &two, &[("a", "c"), ("b", "c")])).contains("rodič"));
        assert!(Diagram::from_call(&input("flow", &two, &cycle)).is_ok());
    }

    fn fits(diagram: &Diagram) {
        let rects = diagram.layout();
        assert_eq!(rects.len(), diagram.nodes.len());
        let map = tiny_skia::Pixmap::decode_png(&diagram.draw().unwrap()).unwrap();
        let (w, h) = (map.width() as f32, map.height() as f32);
        assert!(w <= 2400.0 && h <= 2400.0, "{w}x{h}");
        for (i, a) in rects.iter().enumerate() {
            let inside = a.left() >= 0.0 && a.top() >= 0.0 && a.right() <= w && a.bottom() <= h;
            assert!(inside, "{a:?} mimo {w}x{h}");
            for b in &rects[i + 1..] {
                let apart = a.right() <= b.left()
                    || b.right() <= a.left()
                    || a.bottom() <= b.top()
                    || b.bottom() <= a.top();
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn nothing_overlaps() {
        for shape in ["flow", "net", "tree"] {
            for wide in [false, true] {
                for count in [1, 2, 13, 30] {
                    let mut diagram = Diagram::from_call(&many(shape, count)).unwrap();
                    diagram.wide = wide;
                    fits(&diagram);
                }
            }
        }
        let steps = [("a", "Začátek"), ("b", "Hotovo?"), ("c", "Konec")];
        let back = [("a", "b"), ("b", "c"), ("b", "a"), ("c", "c")];
        fits(&Diagram::from_call(&input("flow", &steps, &back)).unwrap());
    }

    #[test]
    fn links_stay_clear_of_other_boxes() {
        let seven: Vec<String> = (0..8).map(|i| i.to_string()).collect();
        let nodes: Vec<_> = seven.iter().map(|i| (i.as_str(), i.as_str())).collect();
        let children: Vec<_> = seven[1..].iter().map(|i| ("0", i.as_str())).collect();
        let steps = [
            ("s", "Start"),
            ("c", "Ověření"),
            ("f", "Oprava"),
            ("d", "Hotovo"),
        ];
        let back = [("s", "c"), ("c", "f"), ("c", "d"), ("f", "c"), ("s", "d")];
        let cases = [
            input("tree", &nodes, &children),
            input("flow", &steps, &back),
            many("tree", 13),
            many("flow", 30),
        ];
        let mut wrong = Vec::new();
        for (case, call) in cases.iter().enumerate() {
            for wide in [false, true] {
                let mut diagram = Diagram::from_call(call).unwrap();
                diagram.wide = wide;
                let placed = diagram.placed();
                for (i, link) in diagram.links.iter().enumerate() {
                    let crosses = diagram.route(i, &placed).windows(2).any(|pair| {
                        let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
                        (0..=200).any(|step| {
                            let t = step as f32 / 200.0;
                            let (x, y) = (x1 + (x2 - x1) * t, y1 + (y2 - y1) * t);
                            placed.boxes.iter().any(|&(left, top)| {
                                x > left + 1.0
                                    && x < left + BOX.0 - 1.0
                                    && y > top + 1.0
                                    && y < top + BOX.1 - 1.0
                            })
                        })
                    });
                    if crosses {
                        wrong.push((case, wide, link.from, link.to));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn link_labels_are_apart_and_off_the_arrow() {
        let four = [("a", "A"), ("b", "B"), ("c", "C"), ("d", "D")];
        let crossed = [("a", "c"), ("b", "c"), ("a", "d"), ("b", "d")];
        let seven: Vec<String> = (0..8).map(|i| i.to_string()).collect();
        let nodes: Vec<_> = seven.iter().map(|i| (i.as_str(), i.as_str())).collect();
        let children: Vec<_> = seven[1..].iter().map(|i| ("0", i.as_str())).collect();
        // Do „d“ vedou dvě čáry a popisek má jen jedna, u řetězu je druhá okliková.
        let joined = [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")];
        let chain = [("a", "b"), ("b", "c"), ("a", "c")];
        let all = |call: Value| (call, vec!["ano"; 7]);
        let cases = [
            all(input("flow", &four, &crossed)),
            all(input("flow", &four, &[("a", "c"), ("b", "c"), ("c", "d")])),
            all(input("tree", &nodes, &children)),
            (
                input("flow", &four, &joined),
                vec!["ano", "ne", "", "poslat rovnou"],
            ),
            (
                input("flow", &four[..3], &chain),
                vec!["", "poslat rovnou", ""],
            ),
        ];
        let mut wrong = Vec::new();
        for (case, (call, texts)) in cases.iter().enumerate() {
            for wide in [false, true] {
                let mut diagram = Diagram::from_call(call).unwrap();
                diagram.wide = wide;
                for (link, text) in diagram.links.iter_mut().zip(texts) {
                    link.text = text.to_string();
                }
                let placed = diagram.placed();
                let spots: Vec<_> = (0..diagram.links.len())
                    .filter(|&i| !diagram.links[i].text.is_empty())
                    .map(|i| (i, diagram.label_at(i, &placed)))
                    .collect();
                for (at, &(i, (x, y))) in spots.iter().enumerate() {
                    // Popisek nesmí ležet na jiné čáře do téhož prvku, četl by se jako její.
                    for (j, other) in diagram.links.iter().enumerate() {
                        let crossed = j != i
                            && other.to == diagram.links[i].to
                            && diagram.route(j, &placed).windows(2).any(|pair| {
                                let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
                                x1.min(x2) < x + 47.0
                                    && x1.max(x2) > x - 47.0
                                    && y1.min(y2) < y + 12.0
                                    && y1.max(y2) > y - 12.0
                            });
                        if crossed {
                            wrong.push((case, wide, "cizí čára", i, j));
                        }
                    }
                    for &(j, (u, v)) in &spots[at + 1..] {
                        // Krátký popisek je asi 40 × 24 bodů.
                        if (x - u).abs() < 40.0 && (y - v).abs() < 24.0 {
                            wrong.push((case, wide, "popisky", i, j));
                        }
                    }
                    // Nejširší popisek má 190 bodů, hrot šipky je dlouhý i široký 12.
                    let (tx, ty) = *diagram.route(i, &placed).last().unwrap();
                    let (long, half) = match wide {
                        true => ((tx - 12.0, tx), (ty - 6.0, ty + 6.0)),
                        false => ((tx - 6.0, tx + 6.0), (ty - 12.0, ty)),
                    };
                    let over_x = x - 95.0 < long.1 && x + 95.0 > long.0;
                    if over_x && y - 12.0 < half.1 && y + 12.0 > half.0 {
                        wrong.push((case, wide, "šipka", i, i));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn mermaid_is_plain_text() {
        let mut flow = Diagram::from_call(&json!({
            "shape": "flow",
            "title": "Postup",
            "nodes": [
                {"id": "a] --> x[", "text": "Vezmi \"klíč\" [velký]"},
                {"id": "b", "text": "Je\nodemčeno?", "decision": true},
            ],
            "links": [{"from": "a] --> x[", "to": "b", "text": "a|b"}],
        }))
        .unwrap();
        let wanted = "flowchart TD\n    n1[\"Vezmi 'klíč' (velký)\"]\n    \
                      n2{\"Je odemčeno?\"}\n    n1 -->|\"a/b\"| n2\n";
        assert_eq!(flow.mermaid(), wanted);
        flow.wide = true;
        assert!(flow.mermaid().starts_with("flowchart LR\n"));
    }

    #[test]
    fn words_and_wishes() {
        let network = Diagram::from_call(&input(
            "net",
            &[("r", "Router"), ("p", "Počítač")],
            &[("r", "p")],
        ))
        .unwrap();
        assert_eq!(network.spoken(), "Zkouška: 2 prvky.");
        assert!(network.described().contains("Router je spojeno s Počítač"));
        for text in [
            "nakresli diagram domácí sítě",
            "udělej mi schéma zapojení",
            "můžeš nakreslit diagram, jak se peče koláč",
            "diagram firmy",
        ] {
            assert!(wanted(text), "{text}");
        }
        for text in [
            "co je to diagram",
            "nakresli hrocha",
            "přidej úkol nakreslit diagram",
            "nekresli žádný diagram",
            "udělej sloupcový diagram",
        ] {
            assert!(!wanted(text), "{text}");
        }
    }

    #[test]
    fn topic_words_and_screen_questions() {
        let cases = [
            ("udělej schéma, jak založit firmu", true),
            ("nakresli diagram zápisu dítěte do školy", true),
            ("nakresli diagram upozornění v monitoringu", true),
            ("udělej diagram, jak vzniká událost v systému", true),
            ("nakresli diagram založení firmy", true),
            ("vytvoř diagram z toho, co je na obrazovce", true),
            ("udělej diagram z toho, co je na obrazovce", true),
            ("ukaž mi schéma, jak vzniká snímek", true),
            ("chci diagram, jak funguje fotka", true),
            ("ukaž mi schéma toho, co je na obrazovce", true),
            ("sestav to schéma z toho, co je na obrazovce", true),
            ("co ukazuje ten diagram na obrazovce?", false),
            ("můžeš mi vysvětlit to schéma na obrazovce", false),
            ("připomeň mi zítra nakreslit diagram", false),
            ("nakresli diagram a připomeň mi to", false),
            ("dej mi do úkolů nakreslit diagram", false),
        ];
        let wrong: Vec<_> = cases
            .iter()
            .filter(|(text, want)| wanted(text) != *want)
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn a_new_drawing_and_nouns_are_no_change() {
        let network = Diagram::from_call(&input(
            "net",
            &[("r", "Router"), ("p", "Počítač")],
            &[("r", "p")],
        ))
        .unwrap();
        let cases = [
            ("nakresli diagram propojení routeru a počítače", false),
            ("nakresli diagram řízení změn", false),
            ("diagram odstranění závady", false),
            ("udělej diagram jak spojit dvě desky lepidlem", false),
            ("udělej mi nové schéma, jak propojit router", false),
            ("vytvoř schéma, jak smazat účet", false),
            ("sestav diagram, jak přidat router", false),
            ("navrhni schéma, kde spojíš router", false),
            ("nakresli schéma propojení tiskárny", false),
            ("najdi spojení tam a zpátky", false),
            ("spojte router s počítačem", true),
            ("chtěl bych propojit router", true),
            ("udělej v tom diagramu změnu a přidej tiskárnu", true),
            ("přidej tam další sestavu", true),
            ("přidej tam krok vytvoření účtu", true),
            ("přidej do diagramu krok vytvoření účtu", true),
            ("přidej tam krok vytvořit účet", true),
            ("můžeš mi vytvořit schéma, jak propojit router", false),
            ("jak propojit router, nakresli mi schéma", false),
            ("nakreslete schéma, jak propojit router", false),
            ("vytvořte schéma, jak smazat účet", false),
        ];
        let wrong: Vec<_> = cases
            .iter()
            .filter(|(text, want)| may_change(text, &network, true) != *want)
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn only_a_change_of_the_diagram_is_taken() {
        let network = Diagram::from_call(&input(
            "net",
            &[("r", "Router"), ("p", "Počítač")],
            &[("r", "p")],
        ))
        .unwrap();
        for text in [
            "přidej tam tiskárnu",
            "spoj router s počítačem",
            "přejmenuj router na bránu",
        ] {
            assert!(may_change(text, &network, true), "{text}");
            assert!(!may_change(text, &network, false), "{text}");
        }
        for text in [
            "přidej úkol koupit mléko",
            "přidej do kalendáře poradu",
            "smaž poslední úkol",
            "přejmenuj ten soubor",
            "co je to router?",
            "když řeknu síť, přidej tam router",
        ] {
            assert!(!may_change(text, &network, true), "{text}");
        }
        assert!(may_change(
            "přidej do toho diagramu tiskárnu",
            &network,
            false
        ));
        // Brain čte větu, jak zazněla.
        for text in [
            "add a printer to that diagram",
            "add a printer to the diagram",
        ] {
            assert!(may_change(text, &network, false), "{text}");
        }
        assert!(may_change("add a printer to it", &network, true));
        assert!(!may_change("add a task buy milk", &network, true));
    }
}
