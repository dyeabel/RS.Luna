//! Ikony v okně a srpek na ukazateli.
//!
//! Všechny jsou z jedné sady: linka s kulatými konci v mřížce 24 × 24. Zápis cest je stejný jako
//! v SVG (`M`, `L`, `Q`, `Z`), navíc `O` je kruh se středem a poloměrem. Ikony telefonu ve složce
//! `android/app/src/main/res/drawable` jsou nakreslené podle nich.

use tiny_skia::{LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

pub type Icon = &'static str;

pub const TALK: Icon = "M6,4.5 L18,4.5 Q21,4.5 21,7.5 L21,13.5 Q21,16.5 18,16.5 L11.5,16.5 L7,20.5 L7,16.5 L6,16.5 Q3,16.5 3,13.5 L3,7.5 Q3,4.5 6,4.5 Z M8,8.8 L16,8.8 M8,12.3 L13,12.3";
pub const SETTINGS: Icon = "M4,7.5 L11,7.5 M16.6,7.5 L20,7.5 O13.8,7.5 2.8 M4,16.5 L7.4,16.5 M13,16.5 L20,16.5 O10.2,16.5 2.8";
pub const MEMORY: Icon = "M12,6.5 Q8.5,4 3.5,4.8 L3.5,18 Q8.5,17.2 12,19.7 Q15.5,17.2 20.5,18 L20.5,4.8 Q15.5,4 12,6.5 Z M12,6.5 L12,19.7";
pub const OVERVIEW: Icon = "M5,19.5 L5,12.5 M12,19.5 L12,4.5 M19,19.5 L19,9";
pub const QUIT: Icon =
    "M12,3.5 L12,11.5 M7,6.5 Q3.5,9 3.5,12.8 Q3.8,20.5 12,20.5 Q20.2,20.5 20.5,12.8 Q20.5,9 17,6.5";
pub const NEW: Icon = "M12,5 L12,19 M5,12 L19,12";
pub const UP: Icon = "M12,19 L12,5.5 M6,11.2 L12,5.2 L18,11.2";
pub const STOP: Icon = "M7,7 L17,7 L17,17 L7,17 Z";
pub const MIC: Icon = "M12,3 Q15,3 15,6 L15,11 Q15,14 12,14 Q9,14 9,11 L9,6 Q9,3 12,3 Z M5.5,11 Q5.5,17.5 12,17.5 Q18.5,17.5 18.5,11 M12,17.5 L12,21";
pub const TUNE: Icon =
    "M3.5,10 L3.5,14 M7.8,7 L7.8,17 M12,4 L12,20 M16.2,8 L16.2,16 M20.5,10.5 L20.5,13.5";
pub const VOICE: Icon = "O9,8 3.4 M3,19.5 Q3,14.3 9,14.3 Q15,14.3 15,19.5 M16.5,5.8 Q18.6,8 16.5,10.4 M19.4,3.8 Q23,8 19.4,12.4";
pub const SPEAKER: Icon = "M3.5,9.5 L7.5,9.5 L12,5.5 L12,18.5 L7.5,14.5 L3.5,14.5 Z M15.3,9 Q17.3,12 15.3,15 M18.2,6.5 Q22,12 18.2,17.5";
pub const PERSON: Icon = "O12,8 3.8 M4.5,20 Q4.5,14.8 12,14.8 Q19.5,14.8 19.5,20";
pub const CLAUDE: Icon =
    "M12,3 Q12.8,11.2 21,12 Q12.8,12.8 12,21 Q11.2,12.8 3,12 Q11.2,11.2 12,3 Z";
pub const CHIP: Icon = "M7,7 L17,7 L17,17 L7,17 Z M10,3.5 L10,7 M14,3.5 L14,7 M10,17 L10,20.5 M14,17 L14,20.5 M3.5,10 L7,10 M3.5,14 L7,14 M17,10 L20.5,10 M17,14 L20.5,14";
pub const SHIELD: Icon =
    "M12,3 L19,5.8 L19,11.5 Q19,17.8 12,21 Q5,17.8 5,11.5 L5,5.8 Z M9,11.8 L11.3,14 L15.2,9.8";
pub const PLUG: Icon = "M9,3 L9,7.5 M15,3 L15,7.5 M6.5,7.5 L17.5,7.5 L17.5,11 Q17.5,16 12,16 Q6.5,16 6.5,11 Z M12,16 L12,21";
pub const LOCK: Icon =
    "M6,10.5 L18,10.5 L18,20 L6,20 Z M8.5,10.5 L8.5,8 Q8.5,4 12,4 Q15.5,4 15.5,8 L15.5,10.5";
pub const SCREEN: Icon =
    "M3.5,5 L20.5,5 L20.5,16.5 L3.5,16.5 Z M9,20 L15,20 M12,16.5 L12,20 M16.5,13 L17,13";
pub const FOLDER: Icon = "M3.5,6 L9.5,6 L11.5,8.5 L20.5,8.5 L20.5,19 L3.5,19 Z";
pub const BOLT: Icon = "M13,3 L5.5,13.5 L11.5,13.5 L11,21 L18.5,10.5 L12.5,10.5 Z";
pub const BULB: Icon = "M9,17 L15,17 M10,20.5 L14,20.5 M9,17 Q9,14.8 7.5,13.3 Q6,11.7 6,9.5 Q6,3.5 12,3.5 Q18,3.5 18,9.5 Q18,11.7 16.5,13.3 Q15,14.8 15,17";
pub const SPEED: Icon = "M4.7,18.5 Q3.2,16.3 3.2,13.7 Q3.2,5.5 12,5.5 Q20.8,5.5 20.8,13.7 Q20.8,16.3 19.3,18.5 M12,14.5 L16,10";
pub const WEEK: Icon =
    "M4,6 L20,6 L20,20 L4,20 Z M4,10.5 L20,10.5 M8.5,3.5 L8.5,7.5 M15.5,3.5 L15.5,7.5";
pub const BACKUP: Icon =
    "M12,4 L12,14.3 M8,10.3 L12,14.3 L16,10.3 M4.5,15 L4.5,20 L19.5,20 L19.5,15";
pub const BELL: Icon = "M6.5,16.5 L6.5,10.5 Q6.5,4.5 12,4.5 Q17.5,4.5 17.5,10.5 L17.5,16.5 M4.5,16.5 L19.5,16.5 M10.3,19.8 Q12,21 13.7,19.8";
pub const REPEAT: Icon = "M4.5,11 Q4.5,6.5 9,6.5 L18.5,6.5 M15.5,3.5 L18.5,6.5 L15.5,9.5 M19.5,13 Q19.5,17.5 15,17.5 L5.5,17.5 M8.5,14.5 L5.5,17.5 L8.5,20.5";
pub const GAME: Icon = "M8,7 L16,7 Q20,7 21,13 Q22,18 19,18 Q17.5,18 15.5,15.5 L8.5,15.5 Q6.5,18 5,18 Q2,18 3,13 Q4,7 8,7 Z M8.5,9.5 L8.5,13 M6.8,11.3 L10.2,11.3 M15.5,11.3 L15.8,11.3";
pub const PHONE: Icon = "M7,3 L17,3 L17,21 L7,21 Z M11,18 L13,18";

pub const PLAN: Icon = "M4,6 L5.5,7.5 L8,4.5 M4,12.5 L5.5,14 L8,11 M4,19 L5.5,20.5 L8,17.5 M11.5,6 L20.5,6 M11.5,12.5 L20.5,12.5 M11.5,19 L20.5,19";
pub const CHECK: Icon = "O12,12 8.8 M8,12.3 L11,15.2 L16.2,9.2";
pub const FLAG: Icon = "M6,21 L6,4 L18.5,4 L15.5,8.5 L18.5,13 L6,13";
pub const CLIP: Icon = "M17,8 L17,15.5 Q17,20.5 12,20.5 Q7,20.5 7,15.5 L7,7 Q7,3.5 10.3,3.5 Q13.5,3.5 13.5,7 L13.5,15 Q13.5,16.8 12,16.8 Q10.5,16.8 10.5,15 L10.5,8";
pub const FLAME: Icon = "M12,3 Q13,7 16,10 Q18.5,12.5 18.5,15 Q18.5,21 12,21 Q5.5,21 5.5,15 Q5.5,12 8,9.5 Q8.5,12 10,12.5 Q9.5,7 12,3 Z";
pub const MEDAL: Icon =
    "O12,14.5 6 M8.3,9.5 L5.5,3 L10,3 L12,7.5 L14,3 L18.5,3 L15.7,9.5 M12,11.8 L12,17";
pub const CLOCK: Icon = "O12,12 8.8 M12,7 L12,12.3 L15.5,14.3";
pub const TRASH: Icon = "M4.5,6.5 L19.5,6.5 M9,6.5 L9,3.8 L15,3.8 L15,6.5 M6.3,6.5 L7.2,20.5 L16.8,20.5 L17.7,6.5 M10.3,10.5 L10.3,16.5 M13.7,10.5 L13.7,16.5";
pub const COPY: Icon =
    "M8.5,8.5 L19.5,8.5 L19.5,20 L8.5,20 Z M15.5,8.5 L15.5,4 L4.5,4 L4.5,15.5 L8.5,15.5";

fn path(icon: Icon) -> Path {
    let mut path = PathBuilder::new();
    let mut words = icon.split(' ').peekable();
    while let Some(word) = words.next() {
        let point = |word: &str| -> (f32, f32) {
            let (x, y) = word.split_once(',').unwrap();
            (x.parse().unwrap(), y.parse().unwrap())
        };
        let (kind, rest) = word.split_at(1);
        match kind {
            "M" => path.move_to(point(rest).0, point(rest).1),
            "L" => path.line_to(point(rest).0, point(rest).1),
            "Q" => {
                let (by, to) = (point(rest), point(words.next().unwrap()));
                path.quad_to(by.0, by.1, to.0, to.1);
            }
            "O" => path.push_circle(
                point(rest).0,
                point(rest).1,
                words.next().unwrap().parse().unwrap(),
            ),
            _ => path.close(),
        }
    }
    path.finish().unwrap()
}

/// Bílá ikona o straně `size` bodů. Barvu dostane až při kreslení.
pub fn draw(icon: Icon, size: u32) -> Pixmap {
    let mut map = Pixmap::new(size, size).unwrap();
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color_rgba8(255, 255, 255, 255);
    let stroke = Stroke {
        width: 1.9,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    let scale = Transform::from_scale(size as f32 / 24.0, size as f32 / 24.0);
    map.stroke_path(&path(icon), &paint, &stroke, scale, None);
    map
}

/// Srpek měsíce stejného tvaru jako v ikoně programu, `r` je poloměr celého měsíce.
pub fn crescent(cx: f32, cy: f32, r: f32) -> Path {
    // Výřez má střed vpravo nahoře a je o něco menší než měsíc.
    const BITE: (f32, f32, f32) = (0.362, -0.232, 0.826);
    let far = BITE.0.hypot(BITE.1);
    let toward = BITE.1.atan2(BITE.0);
    // Úhel, pod kterým se kruhy protínají, z pohledu měsíce a z pohledu výřezu.
    let outer = ((1.0 + far * far - BITE.2 * BITE.2) / (2.0 * far)).acos();
    let inner = ((far * far + BITE.2 * BITE.2 - 1.0) / (2.0 * far * BITE.2)).acos();
    let mut path = PathBuilder::new();
    let turn = std::f32::consts::TAU;
    let around = (0..=48).map(|i| {
        let a = toward + outer + (turn - 2.0 * outer) * i as f32 / 48.0;
        (a.cos(), a.sin())
    });
    let back = (0..=32).map(|i| {
        let a = toward - (std::f32::consts::PI - inner) - 2.0 * inner * i as f32 / 32.0;
        (BITE.0 + BITE.2 * a.cos(), BITE.1 + BITE.2 * a.sin())
    });
    for (i, (x, y)) in around.chain(back).enumerate() {
        let (x, y) = (cx + r * x, cy + r * y);
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.close();
    path.finish().unwrap()
}

#[cfg(windows)]
mod shown {
    use eframe::egui::{
        Color32, ColorImage, Context, Id, Image, TextureHandle, TextureOptions, Ui,
        load::SizedTexture, vec2,
    };

    use super::{Icon, draw};

    fn texture(ctx: &Context, name: String, picture: impl FnOnce() -> ColorImage) -> TextureHandle {
        let id = Id::unique(&name);
        if let Some(ready) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
            return ready;
        }
        let new = ctx.load_texture(name, picture(), TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, new.clone()));
        new
    }

    fn image(texture: &TextureHandle, size: f32) -> Image<'static> {
        Image::from_texture(SizedTexture::new(texture.id(), vec2(size, size)))
            .fit_to_exact_size(vec2(size, size))
    }

    /// Obrázek přesně na body obrazovky, aby linky nebyly rozmazané.
    fn pixels(ui: &Ui, size: f32) -> u32 {
        (size * ui.pixels_per_point()).round().max(1.0) as u32
    }

    pub fn show(ui: &Ui, icon: Icon, size: f32, color: Color32) -> Image<'static> {
        let side = pixels(ui, size);
        let picture = || {
            let map = draw(icon, side);
            ColorImage::from_rgba_premultiplied([side as usize; 2], map.data())
        };
        image(&texture(ui.ctx(), format!("{side} {icon}"), picture), size).tint(color)
    }

    /// Ikona programu.
    pub fn logo(ui: &Ui, size: f32) -> Image<'static> {
        let side = pixels(ui, size);
        let picture =
            || ColorImage::from_rgba_unmultiplied([side as usize; 2], &crate::hud::icon(side));
        image(&texture(ui.ctx(), format!("{side} luna"), picture), size)
    }
}
#[cfg(windows)]
pub use shown::{logo, show};

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[Icon] = &[
        TALK, SETTINGS, MEMORY, OVERVIEW, QUIT, UP, NEW, STOP, MIC, TUNE, VOICE, SPEAKER, PERSON,
        CLAUDE, CHIP, SHIELD, LOCK, SCREEN, FOLDER, BOLT, BULB, SPEED, WEEK, BACKUP, BELL, REPEAT,
        GAME, PHONE, COPY, PLAN, CHECK, FLAG, CLIP, FLAME, MEDAL, CLOCK, TRASH,
    ];

    #[test]
    fn icons_fit_their_square() {
        for icon in ALL {
            let b = path(icon).bounds();
            assert!(b.left() >= 1.0 && b.right() <= 23.0, "{icon}: {b:?}");
            assert!(b.top() >= 1.0 && b.bottom() <= 23.0, "{icon}: {b:?}");
            assert!(
                draw(icon, 18).pixels().iter().any(|p| p.alpha() > 200),
                "{icon}"
            );
        }
        let moon = crescent(10.0, 10.0, 5.0).bounds();
        assert!(moon.left() > 4.9 && moon.left() < 5.1 && moon.right() < 15.1);
    }

    /// Všechny ikony vedle sebe. `LUNA_OBRAZKY`: kam.
    #[test]
    #[ignore = "jen na prohlédnutí"]
    fn icons_for_a_look() {
        let mut sheet = Pixmap::new(7 * 90, 6 * 90).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(23, 29, 39, 255));
        for (i, icon) in ALL.iter().enumerate() {
            let (x, y) = ((i % 7 * 90 + 15) as i32, (i / 7 * 90 + 15) as i32);
            let paint = tiny_skia::PixmapPaint::default();
            let map = draw(icon, 60);
            sheet.draw_pixmap(x, y, map.as_ref(), &paint, Transform::identity(), None);
        }
        let dir = std::path::PathBuf::from(std::env::var("LUNA_OBRAZKY").unwrap());
        sheet.save_png(dir.join("ikony.png")).unwrap();
    }
}
