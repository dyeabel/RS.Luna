//! Nenápadný ukazatel stavu v rohu obrazovky.
//!
//! Okno je průhledné, vždy nahoře a nikdy nebere fokus. V klidu je vidět jen srpek měsíce
//! a kliknutí propouští. Text se ukáže, až když se něco děje, a kliknutí na něj otevře
//! rozhovor. Přes celou obrazovku, třeba ve hře, propouští kliknutí vždycky.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, Rect, SpreadMode, Stroke, Transform,
};

use crate::{
    icons::crescent,
    numbers::Tag,
    reply::{Text, within},
    settings::{Settings, Store},
};

const WIDTH: f32 = 460.0;
const HEIGHT: f32 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    /// Rozhovor trvá, stačí mluvit bez oslovení.
    Open,
    Listening,
    Working,
    Speaking,
    Confirm,
    Done,
    Error,
}

impl State {
    pub fn color(self) -> (u8, u8, u8) {
        match self {
            Self::Idle | Self::Speaking => (90, 200, 250),
            Self::Listening | Self::Open => (80, 230, 150),
            Self::Working => (150, 170, 255),
            Self::Confirm => (255, 180, 60),
            Self::Done => (80, 230, 150),
            Self::Error => (255, 95, 95),
        }
    }

    /// Stav je poznat i bez barev, podle slova v jazyce aplikace.
    pub fn label(self) -> &'static str {
        let label = match self {
            Self::Idle => Text::default(),
            Self::Open => Text("Poslouchám dál", "Still listening"),
            Self::Listening => Text("Poslouchám", "Listening"),
            Self::Working => Text("Přemýšlím", "Thinking"),
            Self::Speaking => Text("Luna", "Luna"),
            Self::Confirm => Text("Řekněte: souhlasím / ne", "Say: I agree / no"),
            Self::Done => Text("Hotovo", "Done"),
            Self::Error => Text("Chyba", "Error"),
        };
        label.now()
    }

    /// Jak dlouho zůstane, než se ukazatel vrátí do klidu.
    /// Delší text zůstane déle, aby se dal přečíst.
    fn lifetime(self, text: &str) -> Option<Duration> {
        let reading = Duration::from_millis(60 * text.chars().count().min(150) as u64);
        match self {
            Self::Done => Some(Duration::from_secs(3).max(reading)),
            Self::Error => Some(Duration::from_secs(6)),
            _ => None,
        }
    }

    fn animated(self) -> bool {
        matches!(
            self,
            Self::Listening | Self::Working | Self::Speaking | Self::Confirm
        )
    }
}

#[derive(Clone, PartialEq)]
struct Shown {
    state: State,
    text: String,
    /// Kdo odpovídá: „místně“ nebo „Claude“.
    source: Text,
    since: Instant,
}

/// Bez okna (`Hud::off`) se volání jen ignorují.
#[derive(Clone)]
pub struct Hud(Arc<Mutex<Shown>>, Click);

/// Co se stane po kliknutí na bublinu.
type Click = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

/// Dokdy bublina propouští kliknutí, protože jím právě míří Luna.
static ASIDE: Mutex<Option<Instant>> = Mutex::new(None);

/// Luna bude klikat: bublina jí nesmí stát v cestě.
pub fn step_aside() {
    let now = Instant::now();
    let before = ASIDE.lock().unwrap().replace(now + Duration::from_secs(2));
    if before.is_some_and(|until| until > now) {
        return;
    }
    // Okno si toho všimne při dalším překreslení.
    std::thread::sleep(Duration::from_millis(120));
}

impl Hud {
    pub fn off() -> Self {
        Self(
            Arc::new(Mutex::new(Shown {
                state: State::Idle,
                text: String::new(),
                source: Text::default(),
                since: Instant::now(),
            })),
            Click::default(),
        )
    }

    /// Co udělat, když uživatel klikne na bublinu.
    pub fn on_click(&self, act: impl Fn() + Send + 'static) {
        *self.1.lock().unwrap() = Some(Box::new(act));
    }

    pub fn start(store: Store) -> Self {
        let hud = Self::off();
        #[cfg(not(windows))]
        let _ = store;
        #[cfg(windows)]
        {
            let (shown, click) = (Arc::clone(&hud.0), Arc::clone(&hud.1));
            // bez odpovědi: ukazatel
            std::thread::spawn(move || {
                if let Err(e) = window::run(&shown, &click, &store) {
                    crate::problem!("HUD: {e:#}"; "HUD: {e:#}");
                }
            });
        }
        hud
    }

    pub fn set(&self, state: State, text: &str) {
        let mut shown = self.0.lock().unwrap();
        if shown.state != state || shown.text != text {
            *shown = Shown {
                state,
                text: text.to_string(),
                source: shown.source,
                since: Instant::now(),
            };
        }
    }

    /// Kdo vyřizuje aktuální větu. Platí, dokud se nezmění nebo neskončí.
    pub fn source(&self, source: Text) {
        self.0.lock().unwrap().source = source;
    }

    pub fn state(&self) -> State {
        current(&self.0).state
    }

    pub fn text(&self) -> String {
        current(&self.0).text
    }
}

fn current(shown: &Mutex<Shown>) -> Shown {
    let mut shown = shown.lock().unwrap();
    if shown
        .state
        .lifetime(&shown.text)
        .is_some_and(|l| shown.since.elapsed() > l)
    {
        *shown = Shown {
            state: State::Idle,
            text: String::new(),
            source: Text::default(),
            since: Instant::now(),
        };
    }
    shown.clone()
}

pub(crate) fn load_font() -> Option<FontVec> {
    ["segoeui.ttf", "arial.ttf"].iter().find_map(|name| {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()); // stejně: složka
        FontVec::try_from_vec(std::fs::read(format!(r"{dir}\Fonts\{name}")).ok()?).ok()
    })
}

/// Ikona: srpek měsíce a v něm „L“. Souřadnice jsou v podílech strany.
fn picture(size: u32) -> Pixmap {
    let side = size as f32;
    let unit = Transform::from_scale(side, side);
    let fade = |from: (u8, u8, u8), to: (u8, u8, u8)| Paint {
        anti_alias: true,
        shader: LinearGradient::new(
            Point::from_xy(0.1, 0.1),
            Point::from_xy(0.9, 0.9),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(from.0, from.1, from.2, 255)),
                GradientStop::new(1.0, Color::from_rgba8(to.0, to.1, to.2, 255)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap(),
        ..Paint::default()
    };
    let fill = |map: &mut Pixmap, path: &Path, paint: &Paint| {
        map.fill_path(path, paint, FillRule::Winding, unit, None);
    };
    let circle = |x, y, r| PathBuilder::from_circle(x, y, r).unwrap();
    let mut map = Pixmap::new(size, size).unwrap();
    let mut path = PathBuilder::new();
    let (low, high, round) = (0.02, 0.98, 0.24);
    path.move_to(low + round, low);
    path.line_to(high - round, low);
    path.quad_to(high, low, high, low + round);
    path.line_to(high, high - round);
    path.quad_to(high, high, high - round, high);
    path.line_to(low + round, high);
    path.quad_to(low, high, low, high - round);
    path.line_to(low, low + round);
    path.quad_to(low, low, low + round, low);
    path.close();
    let tile = path.finish().unwrap();
    fill(&mut map, &tile, &fade((86, 72, 172), (16, 18, 48)));

    let mut moon = Pixmap::new(size, size).unwrap();
    let light = fade((255, 255, 255), (176, 190, 255));
    fill(&mut moon, &circle(0.49, 0.515, 0.345), &light);
    let bite = Paint {
        blend_mode: BlendMode::DestinationOut,
        ..light
    };
    fill(&mut moon, &circle(0.615, 0.435, 0.285), &bite);
    let plain = PixmapPaint::default();
    map.draw_pixmap(0, 0, moon.as_ref(), &plain, Transform::identity(), None);

    let mut path = PathBuilder::new();
    path.move_to(0.585, 0.235);
    path.line_to(0.585, 0.575);
    path.line_to(0.755, 0.575);
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color_rgba8(92, 214, 255, 255);
    let stroke = Stroke {
        width: 0.1,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    map.stroke_path(&path.finish().unwrap(), &paint, &stroke, unit, None);
    map
}

/// Ikona aplikace v barvách RGBA.
pub fn icon(size: u32) -> Vec<u8> {
    picture(size)
        .pixels()
        .iter()
        .flat_map(|p| {
            let p = p.demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect()
}

/// Horní řádek ukazatele: stav a kdo odpovídá, v jazyce aplikace.
fn headline(state: State, source: Text, s: &Settings) -> String {
    within(s.jazyk, || {
        let label = match state {
            State::Working | State::Speaking | State::Done if source != Text::default() => {
                format!("{} · {}", state.label(), source.now())
            }
            _ => state.label().to_string(),
        };
        if s.anonymni {
            crate::say!("{label} · anonymně", "{label} · anonymous")
        } else {
            label
        }
    })
}

/// Vykreslí celý ukazatel. `t` je čas animace v sekundách.
fn render(
    state: State,
    source: Text,
    text: &str,
    t: f32,
    scale: f32,
    font: Option<&FontVec>,
    s: &Settings,
) -> Pixmap {
    let left_side = s.hud_umisteni.is_left();
    let mut map = Pixmap::new((WIDTH * scale) as u32, (HEIGHT * scale) as u32).unwrap();
    if !s.hud {
        return map;
    }
    let transform = Transform::from_scale(scale, scale);
    // Anonymní režim je vidět pořád, i v klidu.
    let (r, g, b) = if s.anonymni {
        (200, 140, 255)
    } else {
        state.color()
    };
    let paint = |alpha: u8| {
        let mut p = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        p.set_color(Color::from_rgba8(r, g, b, alpha));
        p
    };
    let (cx, cy) = (if left_side { 32.0 } else { WIDTH - 32.0 }, HEIGHT / 2.0);

    if matches!(state, State::Idle | State::Open) {
        let is_open = state == State::Open;
        let moon = crescent(cx, cy, if is_open { 8.0 } else { 7.0 });
        let shine = paint(if is_open || s.anonymni { 230 } else { 130 });
        map.fill_path(&moon, &shine, FillRule::Winding, transform, None);
        // Dokud Luna poslouchá i bez oslovení, svítí u měsíce hvězda.
        if is_open {
            let star = PathBuilder::from_circle(cx + 4.0, cy - 2.5, 2.2).unwrap();
            map.fill_path(&star, &paint(255), FillRule::Winding, transform, None);
        }
        return map;
    }

    let label = headline(state, source, s);
    let lines: Vec<(String, f32, u8)> = match font {
        Some(font) if s.hud_text => {
            let room = WIDTH - 90.0;
            let mut lines = vec![(fit(font, &label, 12.0, room), 12.0, 200)];
            if !text.is_empty() {
                lines.push((fit(font, text, 15.0, room), 15.0, 255));
            }
            lines
        }
        _ => Vec::new(),
    };
    let text_width = lines
        .iter()
        .map(|(s, size, _)| width(font.unwrap(), s, *size))
        .fold(0.0, f32::max);

    let extra = if text_width > 0.0 {
        text_width + 16.0
    } else {
        0.0
    };
    let left = if left_side {
        cx - 26.0
    } else {
        cx - 26.0 - extra
    };
    let text_x = if left_side { cx + 24.0 } else { left + 18.0 };
    let mut back = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    back.set_color(Color::from_rgba8(10, 15, 24, 205));
    let pill = rounded(left, 4.0, 52.0 + extra, HEIGHT - 8.0, 26.0);
    map.fill_path(&pill, &back, FillRule::Winding, transform, None);
    map.stroke_path(
        &pill,
        &paint(60),
        &Stroke {
            width: 1.0,
            ..Stroke::default()
        },
        transform,
        None,
    );

    let round = |width| Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    match state {
        State::Listening | State::Confirm => {
            let pulse = 0.5 + 0.5 * (t * 5.0).sin();
            let halo = PathBuilder::from_circle(cx, cy, 13.0 + 3.0 * pulse).unwrap();
            map.stroke_path(
                &halo,
                &paint((140.0 - 90.0 * pulse) as u8),
                &round(2.0),
                transform,
                None,
            );
            let core = crescent(cx, cy, 8.0);
            map.fill_path(&core, &paint(255), FillRule::Winding, transform, None);
        }
        State::Working => {
            let moon = crescent(cx, cy, 6.0);
            map.fill_path(&moon, &paint(200), FillRule::Winding, transform, None);
            let ring = PathBuilder::from_circle(cx, cy, 12.0).unwrap();
            map.stroke_path(&ring, &paint(60), &round(2.5), transform, None);
            for start in [t * 4.0, t * 4.0 + std::f32::consts::PI] {
                map.stroke_path(
                    &arc(cx, cy, 12.0, start, 1.2),
                    &paint(255),
                    &round(2.5),
                    transform,
                    None,
                );
            }
        }
        State::Speaking => {
            for i in 0..5 {
                let phase = t * 9.0 + i as f32 * 1.3;
                let h = 4.0 + 8.0 * phase.sin().abs();
                let bar = rounded(cx - 13.0 + i as f32 * 5.75, cy - h, 3.0, 2.0 * h, 1.5);
                map.fill_path(&bar, &paint(255), FillRule::Winding, transform, None);
            }
        }
        State::Done => {
            let mut p = PathBuilder::new();
            p.move_to(cx - 8.0, cy);
            p.line_to(cx - 2.0, cy + 6.0);
            p.line_to(cx + 9.0, cy - 6.0);
            map.stroke_path(
                &p.finish().unwrap(),
                &paint(255),
                &round(3.0),
                transform,
                None,
            );
        }
        State::Error => {
            let mut p = PathBuilder::new();
            p.move_to(cx, cy - 9.0);
            p.line_to(cx, cy + 2.0);
            p.move_to(cx, cy + 8.5);
            p.line_to(cx, cy + 9.0);
            map.stroke_path(
                &p.finish().unwrap(),
                &paint(255),
                &round(3.5),
                transform,
                None,
            );
        }
        State::Idle | State::Open => unreachable!(),
    }

    if let Some(font) = font {
        let baselines: &[f32] = if lines.len() == 2 {
            &[23.0, 42.0]
        } else {
            &[34.0]
        };
        for ((line, size, alpha), y) in lines.iter().zip(baselines) {
            let tint = if *size < 15.0 {
                (r, g, b)
            } else {
                (235, 242, 250)
            };
            draw_text(&mut map, font, line, text_x, *y, *size, scale, tint, *alpha);
        }
    }
    map
}

pub(crate) fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> tiny_skia::Path {
    let r = r.min(w / 2.0).min(h / 2.0);
    // Kubická aproximace čtvrtkruhu.
    let k = r * 0.5523;
    let (right, bottom) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.cubic_to(right - r + k, y, right, y + r - k, right, y + r);
    p.line_to(right, bottom - r);
    p.cubic_to(
        right,
        bottom - r + k,
        right - r + k,
        bottom,
        right - r,
        bottom,
    );
    p.line_to(x + r, bottom);
    p.cubic_to(x + r - k, bottom, x, bottom - r + k, x, bottom - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
        .unwrap_or_else(|| PathBuilder::from_rect(Rect::from_xywh(x, y, 1.0, 1.0).unwrap()))
}

fn arc(cx: f32, cy: f32, r: f32, start: f32, sweep: f32) -> tiny_skia::Path {
    let mut p = PathBuilder::new();
    for i in 0..=16 {
        let a = start + sweep * i as f32 / 16.0;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 {
            p.move_to(x, y)
        } else {
            p.line_to(x, y)
        }
    }
    p.finish().unwrap()
}

pub(crate) fn width(font: &FontVec, text: &str, size: f32) -> f32 {
    let font = font.as_scaled(PxScale::from(size * 1.33));
    text.chars().map(|c| font.h_advance(font.glyph_id(c))).sum()
}

/// Zkrátí text, aby se vešel. U dlouhé věty je důležitý začátek.
pub(crate) fn fit(font: &FontVec, text: &str, size: f32, room: f32) -> String {
    if width(font, text, size) <= room {
        return text.to_string();
    }
    let mut short: String = text.to_string();
    while !short.is_empty() && width(font, &format!("{short}…"), size) > room {
        short.pop();
    }
    format!("{}…", short.trim_end())
}

// jen česky: důvod pro překladač
#[expect(clippy::too_many_arguments, reason = "jen vnitřní kreslicí pomůcka")]
pub(crate) fn draw_text(
    map: &mut Pixmap,
    font: &FontVec,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    scale: f32,
    (r, g, b): (u8, u8, u8),
    alpha: u8,
) {
    let px = PxScale::from(size * 1.33 * scale);
    let scaled = font.as_scaled(px);
    let (w, h) = (map.width() as i32, map.height() as i32);
    let mut pen = x * scale;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        let glyph = id.with_scale_and_position(px, point(pen, y * scale));
        pen += scaled.h_advance(id);
        let Some(outline) = font.outline_glyph(glyph) else {
            continue;
        };
        let origin = outline.px_bounds().min;
        outline.draw(|gx, gy, coverage| {
            let (px, py) = (origin.x as i32 + gx as i32, origin.y as i32 + gy as i32);
            if px < 0 || py < 0 || px >= w || py >= h {
                return;
            }
            let a = coverage.clamp(0.0, 1.0) * f32::from(alpha) / 255.0;
            let at = (py * w + px) as usize * 4;
            // Pixmapa má barvy vynásobené průhledností.
            for (dst, src) in map.data_mut()[at..at + 4].iter_mut().zip([r, g, b, 255]) {
                *dst = (f32::from(src) * a + f32::from(*dst) * (1.0 - a)).round() as u8;
            }
        });
    }
}

/// Ukáže uprostřed obrazovky QR kód, dokud platí `open` nebo dokud na něj uživatel neklikne.
/// Popisky jsou v řeči, ve které se volá.
pub fn show_code(modules: Vec<bool>, size: usize, open: impl Fn() -> bool + Send + 'static) {
    let image = code_card(&modules, size, load_font().as_ref());
    let title = Text("Luna: spárovat telefon", "Luna: pair a phone").now();
    #[cfg(windows)]
    // bez odpovědi: ukazatel
    std::thread::spawn(move || {
        if let Err(e) = window::show(title, &image, None, false, open) {
            crate::problem!("QR kód: {e:#}"; "QR code: {e:#}");
        }
    });
    #[cfg(not(windows))]
    drop((image, title, open));
}

fn code_card(modules: &[bool], size: usize, font: Option<&FontVec>) -> Pixmap {
    // Kolem kódu musí zůstat bílý okraj čtyř čtverečků, jinak ho telefon nepřečte.
    let side = 480 / (size + 8);
    let edge = (side * (size + 8)) as f32;
    let (margin, head) = (28.0, 92.0);
    let (w, h) = (edge + 2.0 * margin, edge + head + margin);
    let mut map = Pixmap::new(w as u32, h as u32).unwrap();
    map.fill(Color::from_rgba8(16, 22, 32, 255));
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    let mut fill = |x: f32, y: f32, side: f32, paint: &Paint| {
        let square = tiny_skia::Rect::from_xywh(x, y, side, side).unwrap();
        map.fill_rect(square, paint, Transform::identity(), None);
    };
    fill(margin, head, edge, &paint);
    paint.set_color(Color::BLACK);
    for (i, _) in modules.iter().enumerate().filter(|(_, dark)| **dark) {
        let at = |n: usize| ((n + 4) * side) as f32;
        fill(
            margin + at(i % size),
            head + at(i / size),
            side as f32,
            &paint,
        );
    }
    if let Some(font) = font {
        let white = (235, 240, 246);
        draw_text(
            &mut map,
            font,
            Text(
                "Načtěte kód aplikací Luna v telefonu",
                "Scan the code with the Luna app on your phone",
            )
            .now(),
            margin,
            40.0,
            14.0,
            1.0,
            white,
            255,
        );
        draw_text(
            &mut map,
            font,
            Text(
                "Platí jednou a 5 minut. Kliknutím ho zavřete.",
                "It works once, for 5 minutes. Click it to close.",
            )
            .now(),
            margin,
            68.0,
            11.0,
            1.0,
            white,
            170,
        );
    }
    map
}

/// Štítky s čísly v jednom obrázku a kam na obrazovce patří jeho levý horní roh.
pub fn numbers_card(tags: &[Tag], scale: f32, font: &FontVec) -> Option<(Pixmap, (i32, i32))> {
    // Číslice je vysoká asi 0,7 velikosti písma, na obrazovce musí mít aspoň 12 bodů.
    let size = 19.0 * scale;
    let zero = font.glyph_id('0').with_scale(PxScale::from(size * 1.33));
    let zero = font.outline_glyph(zero)?.px_bounds();
    let high = (zero.height() + 8.0 * scale).ceil() as i32;
    let mut labels: Vec<(String, Label)> = Vec::new();
    for tag in tags {
        let text = tag.number.to_string();
        let wide = (width(font, &text, size) + 12.0 * scale).ceil() as i32;
        // Sudá šířka, aby dva kroky vpravo daly přesně jeden štítek.
        let wide = wide + wide % 2;
        let place = (0..)
            .map(|n| Label {
                x: tag.at.0 + n % 8 * (wide / 2),
                y: tag.at.1 + n / 8 * high,
                wide,
                high,
            })
            .find(|at| !labels.iter().any(|(_, other)| at.covers(other)))?;
        labels.push((text, place));
    }
    let left = labels.iter().map(|(_, l)| l.x).min()?;
    let top = labels.iter().map(|(_, l)| l.y).min()?;
    let right = labels.iter().map(|(_, l)| l.x + l.wide).max()?;
    let bottom = labels.iter().map(|(_, l)| l.y + l.high).max()?;
    let mut map = Pixmap::new((right - left) as u32, (bottom - top) as u32)?;
    let ink = (235, 240, 246);
    let (mut back, mut edge) = (Paint::default(), Paint::default());
    back.set_color(Color::from_rgba8(10, 15, 24, 205));
    edge.set_color(Color::from_rgba8(ink.0, ink.1, ink.2, 170));
    let line = Stroke {
        width: scale,
        ..Stroke::default()
    };
    for (text, label) in &labels {
        let (x, y) = ((label.x - left) as f32, (label.y - top) as f32);
        let (w, h) = (label.wide as f32, label.high as f32);
        let half = scale / 2.0;
        let shape = rounded(x + half, y + half, w - scale, h - scale, 6.0 * scale);
        let still = Transform::identity();
        map.fill_path(&shape, &back, FillRule::Winding, still, None);
        map.stroke_path(&shape, &edge, &line, still, None);
        let text_x = x + (w - width(font, text, size)) / 2.0;
        let base = y + (h - zero.min.y - zero.max.y) / 2.0;
        draw_text(&mut map, font, text, text_x, base, size, 1.0, ink, 255);
    }
    Some((map, (left, top)))
}

/// Místo štítku na obrazovce.
struct Label {
    x: i32,
    y: i32,
    wide: i32,
    high: i32,
}

impl Label {
    fn covers(&self, other: &Self) -> bool {
        self.x < other.x + other.wide
            && other.x < self.x + self.wide
            && self.y < other.y + other.high
            && other.y < self.y + self.high
    }
}

/// Ukáže čísla u prvků okna, dokud platí `open` a okno je vepředu. Potom `open` zhasne.
/// Název okna je v řeči, ve které se volá.
pub fn show_numbers(window: isize, tags: Vec<Tag>, open: Arc<AtomicBool>) {
    let title = Text("Luna: čísla", "Luna: numbers").now();
    #[cfg(windows)]
    // bez odpovědi: ukazatel
    std::thread::spawn(move || {
        if let Err(e) = window::numbers(window, tags, title, &open) {
            crate::problem!("čísla na obrazovce: {e:#}"; "numbers on the screen: {e:#}");
        }
        open.store(false, Ordering::Relaxed);
    });
    #[cfg(not(windows))]
    {
        drop((window, tags, title));
        open.store(false, Ordering::Relaxed);
    }
}

#[cfg(windows)]
mod window {
    use std::{
        ptr::{null, null_mut},
        sync::{
            Mutex,
            atomic::{AtomicBool, Ordering},
        },
        thread::sleep,
        time::{Duration, Instant},
    };

    use anyhow::{Context, Result, bail, ensure};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            SelectObject,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    };

    use super::{
        ASIDE, Click, HEIGHT, Shown, State, WIDTH, current, load_font, numbers_card, render,
    };
    use crate::{
        numbers::Tag,
        settings::{Corner, Settings, Store},
    };

    pub fn run(shown: &Mutex<Shown>, click: &Click, store: &Store) -> Result<()> {
        // SAFETY: okno vytváří, obsluhuje a používá jen toto vlákno.
        let (hwnd, dpi) = unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class: Vec<u16> = "LunaHud\0".encode_utf16().collect(); // stejně: třída okna
            let title: Vec<u16> = "Luna\0".encode_utf16().collect(); // stejně: jméno
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            );
            if hwnd.is_null() {
                bail!("okno nejde vytvořit: {}", std::io::Error::last_os_error()); // jen česky: jen do logu
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            (hwnd, GetDpiForSystem() as f32 / 96.0)
        };

        let font = load_font();
        let clock = Instant::now();
        let mut last: Option<(Shown, Settings)> = None;
        let mut placed = Instant::now() - Duration::from_secs(60);
        let mut at = POINT { x: 0, y: 0 };
        let (mut catches, mut full) = (false, false);
        loop {
            // SAFETY: běžná smyčka zpráv vlastního okna.
            unsafe {
                let mut msg = std::mem::zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        return Ok(());
                    }
                    if msg.message == WM_LBUTTONUP
                        && let Some(act) = &*click.lock().unwrap()
                    {
                        act();
                    }
                    DispatchMessageW(&msg);
                }
            }
            let now = (current(shown), store.get());
            let (what, settings) = &now;
            let scale = dpi * settings.hud_velikost;
            let changed = last.as_ref() != Some(&now);
            if changed || placed.elapsed() > Duration::from_secs(2) {
                full = crate::input::is_fullscreen();
            }
            let aside = ASIDE.lock().unwrap().is_some_and(|at| at > Instant::now());
            // Prázdná místa kolem bubliny propouští kliknutí sám Windows.
            let catch =
                settings.hud && !aside && !matches!(what.state, State::Idle | State::Open) && !full;
            if catch != catches {
                catches = catch;
                // SAFETY: platné okno tohoto vlákna, mění se jen jeho příznak.
                unsafe {
                    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    let through = WS_EX_TRANSPARENT as isize;
                    let style = if catch {
                        style & !through
                    } else {
                        style | through
                    };
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
                }
            }
            // Hlavní panel nebo rozlišení se mohly změnit a jiné okno mohlo být výš.
            let moved = placed.elapsed() > Duration::from_secs(2)
                || last.as_ref().is_some_and(|(_, s)| s != settings);
            if moved {
                placed = Instant::now();
                at = corner(scale, settings.hud_umisteni);
                // SAFETY: platné okno, jen se mění pořadí.
                unsafe {
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
            if moved || changed || (what.state.animated() && settings.hud) {
                let t = clock.elapsed().as_secs_f32();
                let image = render(
                    what.state,
                    what.source,
                    &what.text,
                    t,
                    scale,
                    font.as_ref(),
                    settings,
                );
                paint(hwnd, &image, at)?;
            }
            sleep(Duration::from_millis(if what.state.animated() {
                33
            } else {
                80
            }));
            last = Some(now);
        }
    }

    pub fn numbers(
        window: isize,
        mut tags: Vec<Tag>,
        title: &str,
        open: &AtomicBool,
    ) -> Result<()> {
        // SAFETY: mění jen nastavení tohoto vlákna, neplatné okno vrátí nulu.
        let dpi = unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            GetDpiForWindow(window as _)
        };
        ensure!(dpi != 0, "okno zmizelo"); // jen česky: jen do logu
        // Prvek posunutý zčásti mimo okno má roh nad ním, štítek patří na jeho viditelný kus.
        let area = crate::sight::area_of(window)?;
        for Tag { at: (x, y), .. } in &mut tags {
            *x = (*x).min(area.right).max(area.left);
            *y = (*y).min(area.bottom).max(area.top);
        }
        let font = load_font().context("chybí písmo")?; // jen česky: jen do logu
        let Some((image, at)) = numbers_card(&tags, dpi as f32 / 96.0, &font) else {
            return Ok(());
        };
        // SAFETY: jen čte, které okno je vepředu.
        let front = || unsafe { GetForegroundWindow() } as isize == window;
        show(title, &image, Some(at), true, || {
            open.load(Ordering::Relaxed) && front()
        })
    }

    /// Okno s obrázkem na daném místě, jinak uprostřed obrazovky. Na snímcích obrazovky vidět
    /// není. Zavře ho kliknutí, a když myš propouští (`through`), jen konec `open`.
    pub fn show(
        title: &str,
        image: &tiny_skia::Pixmap,
        at: Option<(i32, i32)>,
        through: bool,
        open: impl Fn() -> bool,
    ) -> Result<()> {
        // SAFETY: okno vytváří, obsluhuje a ruší jen toto vlákno.
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class: Vec<u16> = "LunaKod\0".encode_utf16().collect(); // stejně: třída okna
            let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | if through { WS_EX_TRANSPARENT } else { 0 },
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            );
            if hwnd.is_null() {
                bail!("okno nejde vytvořit: {}", std::io::Error::last_os_error()); // jen česky: jen do logu
            }
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            let (x, y) = at.unwrap_or_else(|| {
                (
                    (GetSystemMetrics(SM_CXSCREEN) - image.width() as i32) / 2,
                    (GetSystemMetrics(SM_CYSCREEN) - image.height() as i32) / 2,
                )
            });
            let painted = paint(hwnd, image, POINT { x, y });
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let mut clicked = false;
            while painted.is_ok() && open() && !clicked {
                let mut msg = std::mem::zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    clicked |= msg.message == WM_LBUTTONUP;
                    DispatchMessageW(&msg);
                }
                sleep(Duration::from_millis(50));
            }
            DestroyWindow(hwnd);
            painted
        }
    }

    fn corner(scale: f32, corner: Corner) -> POINT {
        let mut area = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: funkce vyplní předaný RECT.
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0) };
        POINT {
            x: if corner.is_left() {
                area.left
            } else {
                area.right - (WIDTH * scale) as i32
            },
            y: if corner.is_top() {
                area.top
            } else {
                area.bottom - (HEIGHT * scale) as i32
            },
        }
    }

    fn paint(hwnd: HWND, image: &tiny_skia::Pixmap, at: POINT) -> Result<()> {
        let (w, h) = (image.width() as i32, image.height() as i32);
        // SAFETY: bitmapa má přesně w*h*4 bajtů a všechny objekty se na konci uvolní.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                bail!("nejde vytvořit bitmapu"); // jen česky: jen do logu
            }
            let out = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize);
            let pixels = image.data().as_chunks::<4>().0;
            for (dst, [r, g, b, a]) in out.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
                *dst = [*b, *g, *r, *a];
            }
            let old = SelectObject(dc, bitmap);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &at,
                &SIZE { cx: w, cy: h },
                dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            if ok == 0 {
                bail!("okno nejde překreslit: {}", std::io::Error::last_os_error()); // jen česky: jen do logu
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(State, &str); 8] = [
        (State::Idle, ""),
        (State::Open, ""),
        (State::Listening, ""),
        (State::Working, "„jaké bude zítra v Brně počasí“"),
        (
            State::Speaking,
            "Zítra bude v Brně zataženo, pane, a deštník by nebyl na škodu, jak už to tak bývá.",
        ),
        (State::Confirm, "Mám zapomenout: Pes se jmenuje Rex?"),
        (State::Done, "Otevírám Spotify."),
        (State::Error, "nemám spojení s Claudem"),
    ];

    fn with(edit: impl FnOnce(&mut Settings)) -> Settings {
        let mut s = Settings::default();
        edit(&mut s);
        s
    }

    #[test]
    #[ignore = "přepíše ikonu v assets, spouští se po změně kresby"]
    fn icon_files_are_written() {
        let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
        let pictures = sizes.map(|size| picture(size).encode_png().unwrap());
        let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
        let mut at = 6 + 16 * sizes.len() as u32;
        for (size, png) in sizes.iter().zip(&pictures) {
            // Nula znamená 256.
            ico.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
            ico.extend((png.len() as u32).to_le_bytes());
            ico.extend(at.to_le_bytes());
            at += png.len() as u32;
        }
        ico.extend(pictures.concat());
        std::fs::write("assets/luna.ico", ico).unwrap();
        std::fs::write("assets/ikona.png", picture(512).encode_png().unwrap()).unwrap();
    }

    #[test]
    fn settings_change_the_picture() {
        let font = load_font();
        let columns = |s: &Settings| {
            let map = render(
                State::Done,
                Text::default(),
                "Hotovo",
                0.0,
                1.0,
                font.as_ref(),
                s,
            );
            let w = map.width() as usize;
            let xs: Vec<_> = (0..map.pixels().len())
                .filter(|i| map.pixels()[*i].alpha() > 0)
                .map(|i| i % w)
                .collect();
            (xs.iter().min().copied(), xs.iter().max().copied())
        };
        assert_eq!(columns(&with(|s| s.hud = false)), (None, None));
        assert!(columns(&with(|_| {})).0.unwrap() > 200);
        assert!(
            columns(&with(
                |s| s.hud_umisteni = crate::settings::Corner::VlevoDole
            ))
            .1
            .unwrap()
                < 260
        );
        assert!(columns(&with(|s| s.hud_text = false)).0.unwrap() > 390);
    }

    #[test]
    fn label_follows_the_application_not_the_sentence() {
        use crate::reply::Lang;

        let locally = Text("místně", "locally");
        let app = |jazyk, anonymni| {
            with(|s| {
                s.jazyk = jazyk;
                s.anonymni = anonymni;
            })
        };
        let label = |state, lang| headline(state, locally, &app(lang, false));
        // Řeč věty, při které se kreslí, na štítek vliv nemá.
        for sentence in [Lang::Cs, Lang::En] {
            within(sentence, || {
                assert_eq!(label(State::Working, Lang::En), "Thinking · locally");
                assert_eq!(label(State::Working, Lang::Cs), "Přemýšlím · místně");
                assert_eq!(label(State::Listening, Lang::En), "Listening");
            });
        }

        // Kreslí se podle nastavení, i když je druhý řádek jinou řečí.
        let font = load_font().unwrap();
        let picture = |sentence, lang| {
            let draw = || {
                let s = app(lang, false);
                let said = "Otevírám Spotify.";
                render(State::Working, locally, said, 0.0, 1.0, Some(&font), &s)
            };
            within(sentence, draw).data().to_vec()
        };
        assert_eq!(picture(Lang::Cs, Lang::En), picture(Lang::En, Lang::En));
        assert_ne!(picture(Lang::Cs, Lang::Cs), picture(Lang::Cs, Lang::En));

        let sources = [
            locally,
            Text("z Wikipedie", "from Wikipedia"),
            Text("Claude Code", "Claude Code"),
        ];
        for lang in [Lang::Cs, Lang::En] {
            for (state, _) in ALL {
                for source in sources {
                    let label = headline(state, source, &app(lang, true));
                    assert_eq!(fit(&font, &label, 12.0, WIDTH - 90.0), label);
                }
            }
        }
    }

    #[test]
    fn idle_is_small_and_other_states_are_visible() {
        let font = load_font();
        let painted = |s, t| {
            render(
                s,
                Text::default(),
                t,
                0.3,
                1.0,
                font.as_ref(),
                &Settings::default(),
            )
            .pixels()
            .iter()
            .filter(|p| p.alpha() > 0)
            .count()
        };
        let (idle, open) = (painted(State::Idle, ""), painted(State::Open, ""));
        assert!(idle < 150 && open < 150 && idle < open, "{idle} {open}");
        for (state, text) in &ALL[2..] {
            assert!(painted(*state, text) > 1500, "{state:?}");
        }
    }

    /// Ukáže bublinu na obrazovce a zkusí, kdy chytá kliknutí. Myší nehýbe.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn bubble_catches_clicks_only_with_text() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

        unsafe extern "system" fn mine(hwnd: HWND, found: LPARAM) -> i32 {
            let (mut pid, mut class) = (0, [0_u16; 16]);
            // SAFETY: funkce jen vyplní předané proměnné.
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
                let long = GetClassNameW(hwnd, class.as_mut_ptr(), 16) as usize;
                let name = String::from_utf16_lossy(&class[..long]);
                if pid == std::process::id() && name == "LunaHud" {
                    *(found as *mut isize) = hwnd as isize;
                }
            }
            1
        }
        let wait = || std::thread::sleep(Duration::from_millis(500));
        let hud = Hud::start(Store::in_memory());
        let clicks = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&clicks);
        hud.on_click(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        wait();
        let mut found = 0_isize;
        // SAFETY: ukazatel platí po celou dobu volání.
        unsafe { EnumWindows(Some(mine), (&raw mut found) as LPARAM) };
        assert_ne!(found, 0);
        // SAFETY: čte se jen příznak vlastního okna.
        let through = || unsafe {
            GetWindowLongPtrW(found as HWND, GWL_EXSTYLE) & WS_EX_TRANSPARENT as isize != 0
        };
        assert!(through());
        hud.set(State::Speaking, "Zkouška kliknutí na bublinu.");
        wait();
        assert!(!through());
        // SAFETY: zpráva jde jen vlastnímu oknu.
        unsafe { PostMessageW(found as HWND, WM_LBUTTONUP, 0, 0) };
        wait();
        assert_eq!(clicks.load(Ordering::Relaxed), 1);
        step_aside();
        assert!(through());
        std::thread::sleep(Duration::from_millis(2300));
        assert!(!through());
        hud.set(State::Idle, "");
        wait();
        assert!(through());
    }

    #[test]
    fn result_disappears_by_itself() {
        let hud = Hud::off();
        hud.set(State::Done, "x");
        assert_eq!(hud.state(), State::Done);
        hud.0.lock().unwrap().since = Instant::now() - Duration::from_secs(10);
        assert_eq!(hud.state(), State::Idle);
        hud.set(State::Listening, "");
        hud.0.lock().unwrap().since = Instant::now() - Duration::from_secs(100);
        assert_eq!(hud.state(), State::Listening);
    }

    /// Obrázky pro README a docs: LUNA_OBRAZKY=slozka cargo test pictures_for_readme
    /// Kód na kartě jde opravdu přečíst.
    #[test]
    fn code_card_can_be_scanned() {
        let link = format!(
            "jarvis://sparovat?v=1&a=192.168.100.200&n=pocitac-v-obyvaku&p=47800&o={}&k={}",
            "ab".repeat(32),
            "cd".repeat(16)
        );
        let code = qrcode::QrCode::new(&link).unwrap();
        let modules: Vec<bool> = code
            .to_colors()
            .iter()
            .map(|c| *c == qrcode::Color::Dark)
            .collect();
        let card = code_card(&modules, code.width(), load_font().as_ref());
        if let Ok(dir) = std::env::var("LUNA_OBRAZKY") {
            card.save_png(std::path::Path::new(&dir).join("kod.png"))
                .unwrap();
        }
        let mut seen = rqrr::PreparedImage::prepare_from_greyscale(
            card.width() as usize,
            card.height() as usize,
            |x, y| card.pixel(x as u32, y as u32).unwrap().green(),
        );
        let grids = seen.detect_grids();
        assert_eq!(grids.len(), 1);
        assert_eq!(grids[0].decode().unwrap().1, link);
    }

    #[test]
    fn labels_can_be_read() {
        let font = load_font().unwrap();
        let tag = |number, at| Tag {
            number,
            element: 0,
            at,
        };
        let solid = |map: &Pixmap| map.pixels().iter().filter(|p| p.alpha() > 100).count();
        for scale in [1.0, 1.5] {
            let card = |tags: &[Tag]| numbers_card(tags, scale, &font);
            assert!(card(&[]).is_none());
            for number in [1, 8, 10, 99] {
                let (map, at) = card(&[tag(number, (-40, -25))]).unwrap();
                assert_eq!(at, (-40, -25));
                let (w, h) = (map.width(), map.height());
                // Světlý okraj se do výšky číslic nepočítá.
                let edge = (3.0 * scale) as u32;
                let bright =
                    |y: &u32| (edge..w - edge).any(|x| map.pixel(x, *y).unwrap().red() > 120);
                let rows: Vec<u32> = (edge..h - edge).filter(bright).collect();
                let tall = rows[rows.len() - 1] - rows[0] + 1;
                assert!(tall as f32 >= 12.0 * scale, "{number} {scale}: {tall}");
                // Číslo se do štítku vejde celé a kolem něj je tmavé pozadí.
                assert!(rows[0] > edge && rows[rows.len() - 1] < h - edge - 1);
                for x in [edge, w - edge - 1] {
                    let back = map.pixel(x, h / 2).unwrap();
                    assert!(back.alpha() >= 204 && back.red() < 60, "{back:?}");
                }
            }

            // Stejný roh, skoro stejný roh i celý chumel zůstanou vedle sebe.
            let same = [tag(9, (-40, -25)), tag(10, (-40, -25))];
            let close = [tag(9, (-40, -25)), tag(10, (-33, -20))];
            let crowd: Vec<Tag> = (1..=40).map(|n| tag(n, (7, 7))).collect();
            for tags in [&same[..], &close, &crowd] {
                let alone: usize = tags.iter().map(|t| solid(&card(&[*t]).unwrap().0)).sum();
                assert_eq!(solid(&card(tags).unwrap().0), alone, "{tags:?}");
            }
            let (one, _) = card(&same[1..]).unwrap();
            let (both, _) = card(&same).unwrap();
            assert!(both.width() <= 2 * one.width() && both.height() <= 2 * one.height());

            // Mezi vzdálenými štítky není nic a roh je nejmenší v každém směru zvlášť.
            let (map, at) = card(&[tag(1, (200, -90)), tag(2, (-60, 150))]).unwrap();
            assert_eq!(at, (-60, -90));
            assert_eq!(map.pixel(0, 0).unwrap().alpha(), 0);
            assert_eq!(map.pixel(130, 120).unwrap().alpha(), 0);
            assert!(map.pixel(260 + 4, 10).unwrap().alpha() >= 204);
            assert!(map.pixel(4, 240 + 10).unwrap().alpha() >= 204);
        }
    }

    #[test]
    fn pictures_for_readme() {
        let Ok(folder) = std::env::var("LUNA_OBRAZKY") else {
            return;
        };
        let font = load_font();
        // Štítky na světlém i tmavém okně, dole dva se stejným rohem.
        let mut sheet = Pixmap::new(400, 160).unwrap();
        sheet.fill(Color::WHITE);
        let mut dark = Paint::default();
        dark.set_color(Color::from_rgba8(18, 18, 20, 255));
        let half = Rect::from_xywh(200.0, 0.0, 200.0, 160.0).unwrap();
        sheet.fill_rect(half, &dark, Transform::identity(), None);
        let places = [
            (20, 15),
            (90, 15),
            (185, 15),
            (290, 15),
            (20, 90),
            (20, 90),
            (290, 90),
        ];
        let tags: Vec<Tag> = places
            .into_iter()
            .zip([1, 8, 12, 27, 46, 47, 99])
            .map(|(at, number)| Tag {
                number,
                element: 0,
                at,
            })
            .collect();
        let (card, (x, y)) = numbers_card(&tags, 1.5, font.as_ref().unwrap()).unwrap();
        let plain = PixmapPaint::default();
        sheet.draw_pixmap(x, y, card.as_ref(), &plain, Transform::identity(), None);
        sheet
            .save_png(std::path::Path::new(&folder).join("cisla.png"))
            .unwrap();
        // S `LUNA_JAZYK=en` anglicky, pro README.
        let english = std::env::var("LUNA_JAZYK").is_ok_and(|l| l == "en");
        let said = |czech: &'static str, en| if english { en } else { czech };
        let left = with(|s| {
            s.hud_umisteni = crate::settings::Corner::VlevoDole;
            if english {
                s.jazyk = crate::reply::Lang::En;
            }
        });
        for (name, state, text) in [
            ("ceka", State::Idle, ""),
            ("rozhovor", State::Open, ""),
            ("posloucha", State::Listening, ""),
            (
                "premysli",
                State::Working,
                said(
                    "„spusť v terminálu git status“",
                    "“run git status in the terminal”",
                ),
            ),
            (
                "potvrdit",
                State::Confirm,
                said("Mám spustit příkaz git status?", "Should I run git status?"),
            ),
            (
                "mluvi",
                State::Speaking,
                said(
                    "Hotovo, výsledek je v terminálu.",
                    "Done, the result is in the terminal.",
                ),
            ),
            (
                "hotovo",
                State::Done,
                said("Otevírám Spotify.", "Opening Spotify."),
            ),
            (
                "chyba",
                State::Error,
                said("nemám spojení s Claudem", "no connection to Claude"),
            ),
        ] {
            render(
                state,
                Text("místně", "locally"),
                text,
                0.3,
                2.0,
                font.as_ref(),
                &left,
            )
            .save_png(std::path::Path::new(&folder).join(format!("{name}.png")))
            .unwrap();
        }
    }

    /// Náhled všech stavů: LUNA_HUD_PNG=cesta.png cargo test preview
    #[test]
    fn preview() {
        let Ok(path) = std::env::var("LUNA_HUD_PNG") else {
            return;
        };
        let font = load_font();
        let (w, h) = ((WIDTH * 2.0) as u32, (HEIGHT * 2.0) as u32);
        let mut sheet = Pixmap::new(w, h * ALL.len() as u32).unwrap();
        sheet.fill(Color::from_rgba8(70, 90, 110, 255));
        for (i, (state, text)) in ALL.iter().enumerate() {
            let image = render(
                *state,
                [Text("Claude", "Claude"), Text("místně", "locally")][i % 2],
                text,
                0.3,
                2.0,
                font.as_ref(),
                &with(|s| {
                    s.hud_umisteni = crate::settings::Corner::ALL[i % 2];
                }),
            );
            sheet.draw_pixmap(
                0,
                (i as u32 * h) as i32,
                image.as_ref(),
                &tiny_skia::PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        sheet.save_png(path).unwrap();
    }
}
