//! Skutečný pohled: snímek okna nebo obrazovky a obrázky ze schránky a ze souborů.
//!
//! Čtení přes [`crate::uia`] je přesnější a levnější, ale nevidí obrázky, hry, mapy a plátna.
//! Snímek popisuje místní model a zůstává v paměti počítače, na disk se neukládá. Claude ho
//! dostane jen se svolením uživatele.

use anyhow::{Result, bail, ensure};
use tiny_skia::{ColorU8, Pixmap};

use crate::{guard, matcher::normalize, reply::Text, say};

/// Delší strana obrázku pro model. Větší by si zmenšil sám.
pub const LONGEST: u32 = 1568;
/// Totéž pro hledání místa na kliknutí. Drobné ikony by na menším snímku zanikly.
pub const FINE: u32 = 2560;
/// Jakou část strany okna ukáže pohled zblízka.
const CLOSER: f64 = 2.5;
/// Jak velké okolí nápisu se prohlédne a kolikrát se zvětší.
const AROUND: (u32, u32) = (900, 600);
pub const ZOOM: u32 = 2;

/// Odkud obrázek vzít.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// Okno vepředu.
    Window,
    /// Celá obrazovka, na které je okno vepředu.
    Screen,
    Clipboard,
    /// Obrázek na disku podle slov v názvu.
    File(String),
    /// Jednotlivé monitory, každý zvlášť.
    Monitors(Which),
}

/// Obdélník na ploše, v bodech obrazovky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub area: Area,
    /// Je na něm okno v popředí.
    pub front: bool,
    /// Neleží na něm žádné okno.
    pub empty: bool,
}

/// Na který monitor se uživatel ptá.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Which {
    All,
    Front,
    /// Všechny kromě toho s oknem v popředí.
    Other,
    /// Od jedné, první je ten s oknem v popředí.
    Number(usize),
    /// Jméno podle polohy z [`places`].
    Side(&'static str),
}

/// Jména monitorů podle polohy, ve stejném pořadí. Jediný monitor jméno nemá.
pub fn places(monitors: &[Monitor]) -> Vec<&'static str> {
    let count = monitors.len();
    if count < 2 {
        return vec![""; count];
    }
    // Dvojnásobek středu, ať se nedělí.
    let x = |m: &Monitor| m.area.left + m.area.right;
    let y = |m: &Monitor| m.area.top + m.area.bottom;
    let spread = |at: &dyn Fn(&Monitor) -> i32| {
        let all = monitors.iter().map(at);
        all.clone().max().unwrap_or(0) - all.min().unwrap_or(0)
    };
    let beside = spread(&x) >= spread(&y);
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&i| {
        let m = &monitors[i];
        if beside { (x(m), y(m)) } else { (y(m), x(m)) }
    });
    // Česká jména stran se vybírá monitor, do věty je překládá ten, kdo ji skládá.
    let (first, last) = if beside {
        ("levá", "pravá") // jen česky: jména stran
    } else {
        ("horní", "dolní") // jen česky: jména stran
    };
    // shortcut: jedna řada nebo sloupec, u monitorů do „L“ nebo mřížky to chce jména po dvojicích.
    let mut names = vec!["prostřední"; count]; // jen česky: jméno strany
    names[order[0]] = first;
    names[order[count - 1]] = last;
    names
}

impl Which {
    /// Čísla vybraných monitorů. Chyba je věta pro uživatele.
    pub fn pick(&self, monitors: &[Monitor]) -> Result<Vec<usize>> {
        let count = monitors.len();
        let places = places(monitors);
        let found: Vec<usize> = (0..count)
            .filter(|&i| match *self {
                Which::All => true,
                Which::Front => monitors[i].front,
                Which::Other => !monitors[i].front,
                Which::Number(n) => i + 1 == n,
                Which::Side(side) => places[i] == side,
            })
            .collect();
        if !found.is_empty() {
            return Ok(found);
        }
        if count == 1 {
            bail!(say!(
                "Máte jen jednu obrazovku.",
                "You have only one screen."
            ));
        }
        match *self {
            Which::Number(n) => {
                let nth = match n {
                    3 => Text("Třetí", "third"),
                    4 => Text("Čtvrtou", "fourth"),
                    _ => Text("Takovou", "such"),
                };
                bail!(say!(
                    "{} obrazovku nemáte, připojené jsou {count}.",
                    "You have no {} screen, {count} are connected.",
                    nth.now()
                ))
            }
            Which::Side(side) => {
                // jen česky: klíče jsou jména stran z `places`
                let side = match side {
                    "levá" => Text("Levou", "on the left"),
                    "pravá" => Text("Pravou", "on the right"),
                    "horní" => Text("Horní", "at the top"),
                    "dolní" => Text("Dolní", "at the bottom"),
                    _ => Text("Prostřední", "in the middle"),
                };
                bail!(say!(
                    "{} obrazovku nemáte.",
                    "You have no screen {}.",
                    side.now()
                ))
            }
            _ => bail!(say!(
                "Takovou obrazovku nemáte.",
                "You have no such screen."
            )),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Picture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    pub fn url(&self) -> String {
        data_url("image/png", &self.png)
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}×{})", self.width, self.height)
    }
}

/// Snímek okna i s tím, kde na obrazovce leží, aby se podle něj dalo kliknout.
#[derive(Debug, Clone)]
pub struct Shot {
    pub picture: Picture,
    pub window: isize,
    pub app: String,
    pub origin: (i32, i32),
    /// Kolik bodů obrazovky je jeden bod obrázku.
    pub scale: f64,
}

impl Shot {
    /// Levá a pravá půlka, ať model u širokého monitoru nepřijde o drobné písmo.
    pub fn halves(self) -> [Shot; 2] {
        let cut = |map: &Pixmap, left: u32, width: u32| {
            let area = tiny_skia::IntRect::from_xywh(left as i32, 0, width, self.picture.height)?;
            let png = map.clone_rect(area)?.encode_png().ok()?;
            let picture = Picture {
                png,
                width,
                height: self.picture.height,
            };
            let x = self.origin.0 + (f64::from(left) * self.scale) as i32;
            Some(Shot {
                picture,
                window: self.window,
                app: self.app.clone(),
                origin: (x, self.origin.1),
                scale: self.scale,
            })
        };
        let middle = self.picture.width / 2;
        let halves = Pixmap::decode_png(&self.picture.png).ok().and_then(|map| {
            let right = cut(&map, middle, self.picture.width - middle)?;
            Some([cut(&map, 0, middle)?, right])
        });
        // Vlastní PNG se rozpadnout nemá, v nejhorším dostane model dvakrát celek.
        halves.unwrap_or_else(|| [self.clone(), self])
    }

    /// Místo na obrazovce podle bodu v obrázku.
    pub fn place(&self, x: u32, y: u32) -> Result<(i32, i32)> {
        ensure!(
            x < self.picture.width && y < self.picture.height,
            "{}",
            say!(
                "bod {x}, {y} je mimo snímek {} × {}",
                "point {x}, {y} is outside the {} × {} capture",
                self.picture.width,
                self.picture.height
            )
        );
        let at = |v: u32, origin: i32| origin + ((f64::from(v) + 0.5) * self.scale) as i32;
        Ok((at(x, self.origin.0), at(y, self.origin.1)))
    }

    /// Bod snímku podle místa na obrazovce. `None`, když je mimo něj.
    pub fn find(&self, (x, y): (i32, i32)) -> Option<(u32, u32)> {
        let at = |v: i32, origin: i32, size: u32| {
            let v = u32::try_from(v.checked_sub(origin)?).ok()?;
            Some((f64::from(v) / self.scale) as u32).filter(|v| *v < size)
        };
        let (width, height) = (self.picture.width, self.picture.height);
        Some((at(x, self.origin.0, width)?, at(y, self.origin.1, height)?))
    }
}

/// Co přesně se má vyfotit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Frame {
    Screen,
    Window,
    /// Okno podrobně, na porovnání před kliknutím a po něm.
    Fine,
    /// Okno bod po bodu, na hledání místa ke kliknutí.
    Sharp,
    /// Jen to, co smí vidět Claude: z prohlížeče stránka a nikdy jiné okno přes ni.
    ForClaude,
    /// Jeden celý monitor, `sharp` bez zmenšení. `everything` fotí i terminál a správce hesel,
    /// jen na snímek, který si uživatel vyžádal do telefonu. Model ho tak nedostane.
    Monitor {
        area: Area,
        sharp: bool,
        everything: bool,
    },
}

/// Zmenší obrázek průměrem okolních bodů a uloží ho jako PNG. Vstup je RGBA.
pub fn encode(pixels: &[u8], width: u32, height: u32) -> Result<(Picture, f64)> {
    encode_to(pixels, width, height, LONGEST)
}

fn encode_to(pixels: &[u8], width: u32, height: u32, longest: u32) -> Result<(Picture, f64)> {
    ensure!(
        width > 0 && height > 0 && pixels.len() == (width as usize) * (height as usize) * 4,
        say!(
            "obrázek je prázdný nebo poškozený",
            "the picture is empty or damaged"
        )
    );
    let scale = (f64::from(width.max(height)) / f64::from(longest)).max(1.0);
    let small = |v: u32| ((f64::from(v) / scale).round() as u32).max(1);
    let (w, h) = (small(width), small(height));
    let mut map = Pixmap::new(w, h)
        .ok_or_else(|| anyhow::anyhow!(say!("obrázek je moc velký", "the picture is too big")))?;
    let range = |i: u32, size: u32, all: u32| {
        let from = (u64::from(i) * u64::from(all) / u64::from(size)) as usize;
        let to = (u64::from(i + 1) * u64::from(all) / u64::from(size)) as usize;
        from..to.max(from + 1)
    };
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut count) = ([0u32; 3], 0);
            for sy in range(y, h, height) {
                for sx in range(x, w, width) {
                    let at = (sy * width as usize + sx) * 4;
                    for (s, p) in sum.iter_mut().zip(&pixels[at..at + 3]) {
                        *s += u32::from(*p);
                    }
                    count += 1;
                }
            }
            let [r, g, b] = sum.map(|s| (s / count) as u8);
            map.pixels_mut()[(y * w + x) as usize] = ColorU8::from_rgba(r, g, b, 255).premultiply();
        }
    }
    let picture = Picture {
        png: map.encode_png()?,
        width: w,
        height: h,
    };
    Ok((picture, scale))
}

/// Snímek uložený v PNG, beze změny velikosti.
pub fn open(png: &[u8]) -> Result<Picture> {
    let map = Pixmap::decode_png(png)?;
    Ok(Picture {
        png: png.to_vec(),
        width: map.width(),
        height: map.height(),
    })
}

/// Kolik bodů se mezi dvěma snímky stejného okna viditelně změnilo.
pub fn changed(before: &Picture, after: &Picture) -> Result<usize> {
    if (before.width, before.height) != (after.width, after.height) {
        return Ok(usize::MAX);
    }
    let (before, after) = (
        Pixmap::decode_png(&before.png)?,
        Pixmap::decode_png(&after.png)?,
    );
    let differs = |(a, b): (&[u8; 4], &[u8; 4])| (0..3).any(|i| a[i].abs_diff(b[i]) > 24);
    let pixels = before.data().as_chunks::<4>().0.iter();
    Ok(pixels
        .zip(after.data().as_chunks::<4>().0)
        .filter(|&(a, b)| differs((a, b)))
        .count())
}

/// Obrázek zmenšený tak, aby se delší strana vešla do `longest`, a kolikrát se zmenšil.
pub fn smaller(picture: &Picture, longest: u32) -> Result<(Picture, f64)> {
    if picture.width.max(picture.height) <= longest {
        return Ok((picture.clone(), 1.0));
    }
    // Windows zmenšují hladčeji, na hrubším snímku drobné ikony zanikaly.
    #[cfg(windows)]
    let small = win::decode_to(&picture.png, longest)?;
    #[cfg(not(windows))]
    let small = {
        let map = Pixmap::decode_png(&picture.png)?;
        encode_to(map.data(), map.width(), map.height(), longest)?.0
    };
    let scale = f64::from(picture.width) / f64::from(small.width);
    Ok((small, scale))
}

/// Dvakrát zvětšené okolí nápisu a kde jeho levý horní roh v obrázku leží.
pub fn around(picture: &Picture, (x, y): (u32, u32)) -> Result<(Picture, (u32, u32))> {
    let map = Pixmap::decode_png(&picture.png)?;
    let (width, height) = (map.width().min(AROUND.0), map.height().min(AROUND.1));
    let from = |v: u32, size: u32, all: u32| v.saturating_sub(size / 2).min(all - size);
    let (left, top) = (from(x, width, map.width()), from(y, height, map.height()));
    let mut large = Pixmap::new(width * ZOOM, height * ZOOM)
        .ok_or_else(|| anyhow::anyhow!(say!("obrázek je prázdný", "the picture is empty")))?;
    let paint = tiny_skia::PixmapPaint {
        quality: tiny_skia::FilterQuality::Bicubic,
        ..Default::default()
    };
    let zoom = ZOOM as f32;
    let place = tiny_skia::Transform::from_translate(-(left as f32), -(top as f32));
    let place = place.post_scale(zoom, zoom);
    large.draw_pixmap(0, 0, map.as_ref(), &paint, place, None);
    let picture = Picture {
        png: large.encode_png()?,
        width: large.width(),
        height: large.height(),
    };
    Ok((picture, (left, top)))
}

/// Okolí místa zblízka a kde jeho levý horní roh v obrázku leží.
pub fn closer(picture: &Picture, (x, y): (u32, u32)) -> Result<(Picture, (u32, u32))> {
    let map = Pixmap::decode_png(&picture.png)?;
    let size = |all: u32| ((f64::from(all) / CLOSER) as u32).max(1);
    let (width, height) = (size(map.width()), size(map.height()));
    let from = |v: u32, size: u32, all: u32| v.saturating_sub(size / 2).min(all - size);
    let (left, top) = (from(x, width, map.width()), from(y, height, map.height()));
    let area = tiny_skia::IntRect::from_xywh(left as i32, top as i32, width, height);
    let part = area.and_then(|area| map.clone_rect(area));
    let part = part.ok_or_else(|| {
        anyhow::anyhow!(say!(
            "výřez je mimo obrázek",
            "the crop is outside the picture"
        ))
    })?;
    let picture = Picture {
        png: part.encode_png()?,
        width,
        height,
    };
    Ok((picture, (left, top)))
}

/// Obrázek v podobě, ve které ho bere místní model.
pub fn data_url(kind: &str, data: &[u8]) -> String {
    format!("data:{kind};base64,{}", base64(data))
}

pub fn base64(data: &[u8]) -> String {
    use base64::{Engine, prelude::BASE64_STANDARD};
    BASE64_STANDARD.encode(data)
}

/// Kam se má Luna podívat, když to uživatel pojmenoval: „do prohlížeče na stránku Seznam“.
#[derive(Debug, PartialEq)]
pub struct Inside {
    /// Slova za předložkou. Aplikace z nich je první jedno až tři.
    pub place: Vec<String>,
    pub page: Option<String>,
    /// Nestačí se podívat, něco se tam má udělat.
    pub steps: bool,
}

impl Inside {
    pub fn is_browser(&self) -> bool {
        self.place
            .first()
            .is_some_and(|w| normalize(w).concat().starts_with("prohlizec"))
    }
}

pub fn inside(text: &str) -> Option<Inside> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let at = words.iter().take(5).position(|w| {
        ["podivej", "mrkn", "koukn", "prohledni"]
            .iter()
            .any(|v| w.starts_with(v))
    })?;
    if words.len() > 30 || crate::matcher::is_negated(text) {
        return None;
    }
    let is_page = |w: &str| {
        ["strank", "strance", "veb", "kart", "zalozk"]
            .iter()
            .any(|p| w.starts_with(p))
    };
    let filler = |w: &str| {
        w.starts_with("vebov")
            || w.starts_with("internetov")
            || ["muj", "meho", "mem", "toho", "tom", "ten", "me"].contains(&w)
    };
    let ends = |i: usize| raw[i].ends_with([',', '.', '?', '!', ';']);
    let mut next = at + 1;
    let place = (next..words.len().saturating_sub(1))
        .find(|&i| ["do", "v", "ve"].contains(&words[i].as_str()))
        .and_then(|i| (i + 1..words.len()).find(|&i| !filler(&words[i])));
    let mut named = Vec::new();
    if let Some(from) = place {
        named = raw[from..]
            .iter()
            .take(3)
            .map(|w| w.trim_matches([',', '.', '?', '!']).into())
            .collect();
        next = from + 1;
    }
    // „na stránku Seznam“, po prohlížeči i jen „na Seznam“
    let on = (next..words.len()).find(|&i| words[i] == "na");
    let page = on.and_then(|on| {
        let mut from = on + 1;
        while words.get(from).is_some_and(|w| filler(w) && !is_page(w)) {
            from += 1;
        }
        let said = words.get(from).is_some_and(|w| is_page(w) && !filler(w));
        if said && ends(from) || !said && place.is_none() {
            return None;
        }
        from += usize::from(said);
        let mut name = Vec::new();
        for i in from..words.len().min(from + 4) {
            let other = [
                "a", "co", "kde", "kdo", "kolik", "jestli", "jak", "ktera", "kterou", "tam", "tu",
                "s", "o", "od", "pro", "v", "ve", "do", "mi", "prosim", "ted",
            ];
            if other.contains(&words[i].as_str()) {
                break;
            }
            name.push(raw[i].trim_matches(['„', '“', '"', ',', '.', '?', '!', ';']));
            if ends(i) {
                break;
            }
        }
        (!name.is_empty()).then(|| name.join(" "))
    });
    if named.is_empty() && page.is_none() {
        return None;
    }
    let steps = [
        "najd", "viber", "projd", "porovn", "pridej", "objedn", "klikn", "pust", "prehr", "vipln",
        "napis", "stahn", "prihlas", "shrn",
    ];
    Some(Inside {
        place: named,
        page,
        steps: guard::has(text, &steps),
    })
}

/// Chce uživatel vědět, co je vidět? Klikání a vyplňování sem nepatří.
pub fn wanted(text: &str) -> Option<Source> {
    crate::mixed::either(text, read)
}

fn read(text: &str) -> Option<Source> {
    let words = normalize(text);
    let joined = format!(" {} ", words.join(" "));
    let has = |parts: &[&str]| parts.iter().any(|p| joined.contains(&format!(" {p}")));
    // „Vyfoť obrazovku“ snímek ukládá, „zamkni obrazovku“ je povel, „obrázek nakresli“ taky.
    let acts = [
        "klikn", "klepn", "rozklikn", "odklikn", "zaskrtn", "vipln", "napis", "vifot", "zamkn",
        "udelej", "stahn", "smaz", "otevr", "nakresl", "namaluj", "posli", "uloz", "sjed", "posun",
        "zapn", "vipn", "nastav", "pripom", "kup", "prihlas", "zavr", "prepn",
    ];
    // „Hledej na stránce“ je klávesová zkratka, ne pohled.
    let shortcut = matches!(
        crate::local::window::find(text),
        Some(crate::tools::Action::Shortcut(_))
    );
    if words.len() > 25
        || shortcut
        || guard::has(text, &acts)
        || crate::drawing::wanted(text).is_some()
    {
        return None;
    }
    if let Some(which) = which_monitor(&words) {
        return Some(Source::Monitors(which));
    }
    // „Co je na obrázku“, „popiš tu fotku ze schránky“, „co je na fotce dovolená“
    const PICTURE: &[&str] = &[
        "obraz",
        "fotk",
        "fotce",
        "fotc",
        "fotografi",
        "screenshot",
        "snim",
    ];
    let is_picture = |w: &String| {
        PICTURE.iter().any(|p| w.starts_with(p)) && !w.starts_with("obrazovk") && w != "obrazovce"
    };
    let asks = has(&[
        "co ",
        "kdo ",
        "kde ",
        "kolik ",
        "popis",
        "precti",
        "podivej",
        "mrkni",
        "rekni",
        "jak",
        "poznas",
        "vidis",
        "prohledni",
        "kter",
        "je ",
    ]);
    // „Co je to screenshot“ je otázka na význam slova.
    let meaning = joined.starts_with(" co je to ") && words.len() == 4;
    if asks
        && !meaning
        && let Some(at) = words.iter().position(is_picture)
    {
        let rest: Vec<&str> = words[at + 1..].iter().map(String::as_str).collect();
        let here = [
            "ve", "v", "ze", "z", "co", "kde", "kdo", "je", "a", "na", "vidis", "jsou", "mam",
            "prosim", "schrance", "schranki", "ted", "kolik", "za", "to",
        ];
        return match rest.first() {
            Some(first) if !here.contains(first) && rest.len() <= 5 && words[at] != "obrazu" => {
                Some(Source::File(rest.join(" ")))
            }
            _ => Some(Source::Clipboard),
        };
    }
    let looking = has(&["podivej", "mrkni", "koukni", "prohledni", "popis", "co "]);
    if has(&["na cele obrazovce", "na monitoru", "na cele plose"])
        || (looking && has(&["celou obrazovku", "cely monitor"]))
    {
        return Some(Source::Screen);
    }
    let whole = [
        "co vidis",
        "co ted vidis",
        "vidis to",
        "vidis obrazovku",
        "na co se divam",
        "na co koukam",
        "co se tu deje",
        "co to je za chibu",
        "co je to za chibu",
        "co je tohle za chibu",
        "co znamena ta chiba",
        "co znamena tahle chiba",
    ];
    let looks = has(&[
        "podivej se",
        "podivejte se",
        "mrkni",
        "koukni",
        "prohledni si",
    ]) && has(&[
        "obrazovk", "okn", "na tohle", "na to ", "sem ", "stranku", "monitor",
    ]);
    let here = has(&[
        "na obrazovce",
        "na strance",
        "na teto strance",
        "na tehle strance",
        "na tomhle webu",
        "na tomto webu",
        "v tomhle okne",
        "v tomto okne",
        "v tom okne",
        "tuhle stranku",
        "tuto stranku",
        "tu stranku",
        "tuhle obrazovku",
        "popis obrazovku",
    ]);
    // „Najdi na stránce nejlevnější“ potřebuje víc kroků, „shrň“ a „přečti“ celou stránku.
    let steps = [
        "najd", "viber", "projd", "porovn", "pridej", "objedn", "shrn", "precti", "preloz", "oprav",
    ];
    let steps = guard::has(text, &steps);
    (!steps && (looks || here || has(&whole))).then_some(Source::Window)
}

/// „Co je na druhé obrazovce“, „popiš levý monitor“, „co je na obou monitorech“.
fn which_monitor(words: &[String]) -> Option<Which> {
    let starts = |w: &String, parts: &[&str]| parts.iter().any(|p| w.starts_with(p));
    let looks = words
        .iter()
        .any(|w| starts(w, &["popis", "podivej", "mrkni", "koukni"]));
    let asks = looks
        || words
            .iter()
            .any(|w| w == "co" || starts(w, &["vidis", "kter"]));
    if !asks {
        return None;
    }
    let at = words
        .iter()
        .position(|w| starts(w, &["obrazovk", "obrazovce", "monitor", "displej"]))?;
    // Bez pobídky k podívání jde jen o „na tom druhém monitoru“: „na“ otevírá sousloví a obrazovka
    // je v šestém pádě. „Co říkáš na druhý monitor“ ani „na připojení druhého monitoru“ pohled není.
    let on = || {
        let place = [
            "obrazovce",
            "obrazovkach",
            "monitoru",
            "monitorech",
            "displeji",
            "displejich",
        ];
        let pointing = [
            "tom", "tomhle", "tomto", "te", "tehle", "teto", "tej", "ty", "tech", "mem", "me",
            "mym", "moji", "mojem", "mych", "obou", "vsech",
        ];
        let na = words[..at].iter().rposition(|w| w == "na");
        place.contains(&words[at].as_str())
            && match na.map(|na| &words[na + 1..at]) {
                Some([] | [_]) => true,
                Some([first, _]) => pointing.contains(&first.as_str()),
                _ => false,
            }
    };
    if !looks && !on() {
        return None;
    }
    let before = at.checked_sub(1).map_or("", |i| words[i].as_str());
    let is = |parts: &[&str]| parts.iter().any(|p| before.starts_with(p));
    let which = match () {
        () if is(&["obou", "obe", "vsech"]) => Which::All,
        () if is(&["ostatn", "jin"]) => Which::Other,
        () if is(&["tomhle", "tomto", "tenhle", "tuhle"]) => Which::Front,
        () if is(&["prvn"]) => Which::Number(1),
        // „Druh monitoru“ je typ, ne druhá obrazovka, a „levný“ není levý.
        () if is(&["druh"]) && !["druh", "druhu"].contains(&before) => Which::Number(2),
        () if is(&["treti"]) => Which::Number(3),
        () if is(&["ctvrt"]) => Which::Number(4),
        () if is(&["lev"]) && !before.starts_with("levn") => Which::Side("levá"), // jen česky: jméno strany
        () if is(&["prav"]) => Which::Side("pravá"), // jen česky: jméno strany
        () if is(&["horn"]) => Which::Side("horní"), // jen česky: jméno strany
        () if is(&["doln"]) => Which::Side("dolní"), // jen česky: jméno strany
        () if is(&["prostredn"]) => Which::Side("prostřední"), // jen česky: jméno strany
        () if starts(&words[at], &["obrazovkach", "monitorech", "displejich"]) => Which::All,
        () => return None,
    };
    Some(which)
}

/// Co se má z obrázku zjistit, když věta sama žádná otázka není.
pub fn question(text: &str) -> String {
    let words = normalize(text);
    let bare = ["podivej", "podivejte", "mrkni", "koukni"]
        .iter()
        .any(|v| words.iter().take(3).any(|w| w == v))
        && !words.iter().any(|w| {
            [
                "a", "co", "kde", "kdo", "kolik", "jestli", "zda", "jak", "proc", "ktere", "ktera",
                "kteri", "jaki", "jaka", "jake",
            ]
            .contains(&w.as_str())
        });
    if bare {
        "Co je tu vidět a co se tu děje?".into() // jen česky: otázka pro model
    } else {
        text.into()
    }
}

#[cfg(windows)]
pub use win::{area_of, clipboard, decode, monitors, shot};

#[cfg(windows)]
mod win {
    use std::ptr::null_mut;

    use crate::say;
    use anyhow::{Context, Result, bail, ensure};
    use windows::{
        Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
            BitmapTransform, ColorManagementMode, ExifOrientationMode,
        },
        Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };
    use windows_sys::Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::{
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap,
                CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors,
                GetDC, GetDIBits, GetMonitorInfoW, GetObjectW, HBITMAP, HDC, HMONITOR,
                MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY,
                SelectObject,
            },
        },
        System::DataExchange::GetClipboardData,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::{
                GetSystemMetrics, GetWindowRect, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
                SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
            },
        },
    };

    use super::{Area, FINE, Frame, LONGEST, Monitor, Picture, Shot, encode, encode_to};

    const CF_BITMAP: u32 = 2;

    pub fn shot(frame: Frame) -> Result<Shot> {
        aware();
        // Vyžádaný snímek do telefonu fotí, co je vidět, a oknem v popředí nehýbe.
        if let Frame::Monitor {
            area,
            sharp,
            everything: true,
        } = frame
        {
            return shoot_monitor(area, sharp, 0, String::new());
        }
        let (window, app) = crate::uia::front()?;
        if frame == Frame::Screen {
            return shoot(monitor_of(window)?, window, app, LONGEST);
        }
        if let Frame::Monitor { area, sharp, .. } = frame {
            ensure!(
                !shows_private(area),
                say!(
                    "na obrazovce je soukromé okno",
                    "there is a private window on the screen"
                )
            );
            return shoot_monitor(area, sharp, window, app);
        }
        let claude = frame == Frame::ForClaude;
        crate::screen::check_app(&app, claude)?;
        let area = area_of(window)?;
        let longest = match frame {
            Frame::Fine => FINE,
            Frame::Sharp => u32::MAX,
            _ => LONGEST,
        };
        let shot = shoot(area, window, app, longest)?;
        if claude {
            // Přes okno může ležet oznámení nebo jiné okno, které uživatel ukázat nechtěl.
            for y in (area.top + 12..area.bottom - 12).step_by(32) {
                for x in (area.left + 12..area.right - 12).step_by(32) {
                    ensure!(
                        crate::uia::belongs(window, (x, y)),
                        "přes okno je vidět jiné, snímek ti nedám" // jen česky: pro Clauda
                    );
                }
            }
        }
        Ok(shot)
    }

    /// Celý monitor, `sharp` bez zmenšení.
    fn shoot_monitor(area: Area, sharp: bool, window: isize, app: String) -> Result<Shot> {
        let area = RECT {
            left: area.left,
            top: area.top,
            right: area.right,
            bottom: area.bottom,
        };
        shoot(area, window, app, if sharp { u32::MAX } else { LONGEST })
    }

    /// Obrazovka, na které okno je.
    fn monitor_of(window: isize) -> Result<RECT> {
        // SAFETY: neplatné okno dostane nejbližší monitor.
        bounds(unsafe { MonitorFromWindow(window as _, MONITOR_DEFAULTTONEAREST) })
    }

    fn bounds(monitor: HMONITOR) -> Result<RECT> {
        // SAFETY: struktura je obyčejná data s vyplněnou velikostí.
        unsafe {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            ensure!(
                GetMonitorInfoW(monitor, &mut info) != 0,
                say!("obrazovku nevidím", "I can’t see the screen")
            );
            Ok(info.rcMonitor)
        }
    }

    /// Připojené monitory, první ten s oknem v popředí, ostatní zleva a shora.
    pub fn monitors() -> Result<Vec<Monitor>> {
        unsafe extern "system" fn add(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            list: LPARAM,
        ) -> i32 {
            // SAFETY: `list` je ukazatel na vektor z volání níže, které na konec výčtu čeká.
            unsafe { (*(list as *mut Vec<HMONITOR>)).push(monitor) };
            1
        }
        aware();
        let front = crate::uia::front_unmoved();
        let mut handles: Vec<HMONITOR> = Vec::new();
        // SAFETY: vektor žije po celou dobu výčtu, ten běží na tomto vlákně.
        unsafe {
            let list = (&raw mut handles) as LPARAM;
            EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(add), list);
        }
        ensure!(
            !handles.is_empty(),
            say!("žádnou obrazovku nevidím", "I can’t see any screen")
        );
        // SAFETY: neplatné okno dostane nejbližší monitor.
        let at_front = unsafe { MonitorFromWindow(front as _, MONITOR_DEFAULTTONEAREST) };
        let windows = windows_shown();
        let mut monitors = Vec::new();
        for handle in handles {
            let area = bounds(handle)?;
            let area = Area {
                left: area.left,
                top: area.top,
                right: area.right,
                bottom: area.bottom,
            };
            monitors.push(Monitor {
                area,
                front: handle == at_front,
                empty: !windows.iter().any(|(_, _, on)| overlap(area, on).is_some()),
            });
        }
        monitors.sort_by_key(|m| (!m.front, m.area.left, m.area.top));
        Ok(monitors)
    }

    /// Aplikaci z Microsoft Store hlásí seznam oken jako její rám, o soukromí rozhoduje vnitřek.
    /// Nezjistí-li se, zůstane rám, a ten se nefotí.
    pub(super) fn program(listed: String, inside: impl FnOnce() -> Result<String>) -> String {
        if listed != "applicationframehost" {
            return listed;
        }
        inside().unwrap_or(listed)
    }

    /// Okna na ploše s programem a místem, minimalizovaná ne.
    fn windows_shown() -> Vec<(isize, String, RECT)> {
        crate::closing::on_taskbar()
            .into_iter()
            .filter(|w| !w.minimized)
            .filter_map(|w| {
                let app = program(w.app, || crate::uia::app_of(w.window));
                Some((w.window, app, area_of(w.window).ok()?))
            })
            .collect()
    }

    fn overlap(area: Area, window: &RECT) -> Option<Area> {
        let part = Area {
            left: area.left.max(window.left),
            top: area.top.max(window.top),
            right: area.right.min(window.right),
            bottom: area.bottom.min(window.bottom),
        };
        (part.left < part.right && part.top < part.bottom).then_some(part)
    }

    /// Je na monitoru vidět terminál nebo správce hesel? Ty se nefotí.
    fn shows_private(area: Area) -> bool {
        windows_shown().iter().any(|(window, app, at)| {
            let private =
                crate::terminal::is_terminal(app) || crate::screen::check_app(app, false).is_err();
            let Some(part) = overlap(area, at).filter(|_| private) else {
                return false;
            };
            // Okno celé schované za jiným na snímku není.
            (part.top + 12..part.bottom).step_by(32).any(|y| {
                (part.left + 12..part.right)
                    .step_by(32)
                    .any(|x| crate::uia::belongs(*window, (x, y)))
            })
        })
    }

    /// Bez toho by se na displeji se zvětšením fotila jen část okna.
    fn aware() {
        // SAFETY: mění jen nastavení tohoto vlákna.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }

    /// Viditelná část okna bez neviditelných okrajů.
    pub fn area_of(window: isize) -> Result<RECT> {
        // SAFETY: výstupy mají správnou velikost, neplatné okno funkce odmítnou.
        unsafe {
            let mut area: RECT = std::mem::zeroed();
            let known = DwmGetWindowAttribute(
                window as _,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&raw mut area).cast(),
                size_of::<RECT>() as u32,
            ) == 0;
            ensure!(
                known || GetWindowRect(window as _, &mut area) != 0,
                "okno zmizelo"
            );
            let (left, top) = (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
            );
            area.left = area.left.max(left);
            area.top = area.top.max(top);
            area.right = area.right.min(left + GetSystemMetrics(SM_CXVIRTUALSCREEN));
            area.bottom = area.bottom.min(top + GetSystemMetrics(SM_CYVIRTUALSCREEN));
            Ok(area)
        }
    }

    fn shoot(area: RECT, window: isize, app: String, longest: u32) -> Result<Shot> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        ensure!(
            width > 0 && height > 0,
            say!(
                "okno není na obrazovce vidět",
                "the window is not visible on the screen"
            )
        );
        // SAFETY: všechno, co se vytvoří, se zase uvolní, a chyby se kontrolují až potom.
        let pixels = unsafe {
            let screen = GetDC(null_mut());
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let before = SelectObject(memory, bitmap);
            let copied = BitBlt(
                memory, 0, 0, width, height, screen, area.left, area.top, SRCCOPY,
            );
            SelectObject(memory, before);
            let pixels = pixels_of(bitmap);
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
            ensure!(
                copied != 0,
                say!(
                    "obrazovku teď vyfotit nejde",
                    "the screen can’t be captured right now"
                )
            );
            pixels?.0
        };
        // Chráněné video a některé hry dají jen černou plochu.
        let first = &pixels[..3];
        ensure!(
            pixels.chunks(4).any(|p| &p[..3] != first),
            say!(
                "okno se nenechá vyfotit, snímek je prázdný",
                "the window can’t be captured, the picture is empty"
            )
        );
        let (picture, scale) = encode_to(&pixels, width as u32, height as u32, longest)?;
        Ok(Shot {
            picture,
            window,
            app,
            origin: (area.left, area.top),
            scale,
        })
    }

    /// Body bitmapy jako RGBA.
    fn pixels_of(bitmap: HBITMAP) -> Result<(Vec<u8>, u32, u32)> {
        // SAFETY: pole má přesně velikost, o kterou si volání říká.
        unsafe {
            let mut about: BITMAP = std::mem::zeroed();
            let size = size_of::<BITMAP>() as i32;
            ensure!(
                GetObjectW(bitmap, size, (&raw mut about).cast()) != 0,
                say!("obrázek nejde přečíst", "the picture can’t be read")
            );
            let (width, height) = (about.bmWidth, about.bmHeight.abs());
            ensure!(
                width > 0 && height > 0 && i64::from(width) * i64::from(height) < 200_000_000,
                say!(
                    "obrázek je prázdný nebo moc velký",
                    "the picture is empty or too big"
                )
            );
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Záporná výška znamená řádky odshora.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            let screen = GetDC(null_mut());
            let lines = GetDIBits(
                screen,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            ReleaseDC(null_mut(), screen);
            ensure!(
                lines == height,
                say!("obrázek nejde přečíst", "the picture can’t be read")
            );
            for p in pixels.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
                p[3] = 255;
            }
            Ok((pixels, width as u32, height as u32))
        }
    }

    pub fn clipboard() -> Result<Picture> {
        let _open = crate::clipboard::open()?;
        // SAFETY: bitmapa patří schránce a je platná, dokud je otevřená.
        let bitmap = unsafe { GetClipboardData(CF_BITMAP) };
        if bitmap.is_null() {
            bail!(say!(
                "ve schránce žádný obrázek není",
                "there is no picture in the clipboard"
            ));
        }
        let (pixels, width, height) = pixels_of(bitmap)?;
        Ok(encode(&pixels, width, height)?.0)
    }

    /// Otevře obrázek v kterémkoli formátu, který Windows umí.
    pub fn decode(file: &[u8]) -> Result<Picture> {
        decode_to(file, LONGEST)
    }

    pub fn decode_to(file: &[u8], longest: u32) -> Result<Picture> {
        // SAFETY: běžná příprava COM na tomto vlákně.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(file)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?
            .join()
            .with_context(|| say!("tenhle obrázek otevřít neumím", "I can’t open this picture"))?;
        let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        let scale = (f64::from(width.max(height)) / f64::from(longest)).max(1.0);
        let small = |v: u32| ((f64::from(v) / scale) as u32).max(1);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(small(width))?;
        transform.SetScaledHeight(small(height))?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let data = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Rgba8,
                BitmapAlphaMode::Ignore,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?
            .DetachPixelData()?;
        let (mut w, mut h) = (small(width), small(height));
        // Fotka z telefonu bývá otočená až podle značky v souboru.
        if decoder.OrientedPixelWidth()? != width {
            (w, h) = (h, w);
        }
        Ok(encode_to(&data, w, h, longest)?.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_place_is_recognised() {
        for (text, first, page, steps) in [
            (
                "Podívej se ke mně do prohlížeče na stránku Crunchyroll.",
                "prohlížeče",
                Some("Crunchyroll"),
                false,
            ),
            ("podívej se do prohlížeče", "prohlížeče", None, false),
            (
                "Mrkni do webového prohlížeče na Seznam zprávy, co je nového",
                "prohlížeče",
                Some("Seznam zprávy"),
                false,
            ),
            (
                "podívej se na stránku Alza a najdi nejlevnější myš",
                "",
                Some("Alza"),
                true,
            ),
            ("koukni se do Discordu", "Discordu", None, false),
        ] {
            let found = inside(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(
                found.place.first().map_or("", String::as_str),
                first,
                "{text}"
            );
            assert_eq!(found.page.as_deref(), page, "{text}");
            assert_eq!(found.steps, steps, "{text}");
        }
        for text in [
            "podívej se na tuhle stránku",
            "podívej se na stránku, kterou mám otevřenou",
            "podívej se na to",
            "co je to prohlížeč",
            "nedívej se do prohlížeče",
        ] {
            assert_eq!(inside(text), None, "{text}");
        }
    }

    #[test]
    fn pictures_are_reduced_and_places_found() {
        // Levá půlka červená, pravá modrá.
        let (w, h) = (3136u32, 100u32);
        let pixels: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                if i % w < w / 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            })
            .collect();
        let (picture, scale) = encode(&pixels, w, h).unwrap();
        assert_eq!((picture.width, picture.height, scale), (1568, 50, 2.0));
        let back = Pixmap::decode_png(&picture.png).unwrap();
        assert_eq!(back.pixel(10, 10).unwrap().red(), 255);
        assert_eq!(back.pixel(1500, 10).unwrap().blue(), 255);
        let shot = Shot {
            picture,
            window: 0,
            app: String::new(),
            origin: (-100, 40),
            scale,
        };
        assert_eq!(shot.place(100, 10).unwrap(), (101, 61));
        assert!(shot.place(1568, 0).is_err());
        assert!(encode(&[0; 7], 2, 1).is_err());
        // Zelený čtverec 20 × 20 je změna, stejný snímek ne.
        let plain = encode(&[90; 200 * 100 * 4], 200, 100).unwrap().0;
        let mut marked = [90; 200 * 100 * 4];
        for (i, pixel) in marked.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if i % 200 < 20 && i / 200 < 20 {
                *pixel = [0, 255, 0, 255];
            }
        }
        let marked = encode(&marked, 200, 100).unwrap().0;
        assert_eq!(changed(&plain, &plain).unwrap(), 0);
        assert_eq!(changed(&plain, &marked).unwrap(), 400);
        // Zblízka u pravého okraje zůstane výřez uvnitř a barva na svém místě.
        let (part, from) = closer(&shot.picture, (1560, 0)).unwrap();
        assert_eq!((part.width, part.height, from), (627, 20, (941, 0)));
        let part = Pixmap::decode_png(&part.png).unwrap();
        assert_eq!(part.pixel(0, 0).unwrap().blue(), 255);
    }

    #[test]
    fn looking_is_recognised() {
        use Source::{Clipboard, File, Screen, Window};
        for (text, source) in [
            ("Co vidíš?", Some(Window)),
            ("Podívej se na obrazovku.", Some(Window)),
            ("Co se děje na obrazovce?", Some(Window)),
            ("Mrkni na tohle okno, co je to za chybu?", Some(Window)),
            ("Kolik stojí ta židle na téhle stránce?", Some(Window)),
            ("Co je na celé obrazovce?", Some(Screen)),
            ("Podívej se na celou obrazovku.", Some(Screen)),
            ("Co je na tom obrázku?", Some(Clipboard)),
            ("Popiš obrázek ve schránce.", Some(Clipboard)),
            ("Přečti text z té fotky.", Some(Clipboard)),
            ("Co je na fotce dovolená?", Some(File("dovolena".into()))),
            ("Klikni na obrazovce na Přihlásit.", None),
            ("Najdi na téhle stránce nejlevnější stůl.", None),
            ("Shrň mi tuhle stránku.", None),
            ("Přečti mi tuhle stránku.", None),
            ("Vyfoť obrazovku.", None),
            ("Zamkni obrazovku.", None),
            ("Otevři obrázky.", None),
            ("Nakresli obrázek kočky.", None),
            ("Kolik je hodin?", None),
            ("Co je to fotosyntéza?", None),
            ("Jaké mám úkoly?", None),
        ] {
            assert_eq!(wanted(text), source, "{text}");
        }
    }

    fn monitor(left: i32, top: i32, front: bool) -> Monitor {
        let area = Area {
            left,
            top,
            right: left + 1920,
            bottom: top + 1080,
        };
        Monitor {
            area,
            front,
            empty: false,
        }
    }

    #[test]
    fn monitors_are_named_by_place() {
        let one = [monitor(0, 0, true)];
        assert_eq!(places(&one), [""]);
        // Pořadí jména nemění, první bývá ten s oknem v popředí.
        let beside = [monitor(0, 0, true), monitor(-1920, 0, false)];
        assert_eq!(places(&beside), ["pravá", "levá"]);
        let above = [monitor(0, 0, true), monitor(200, -1080, false)];
        assert_eq!(places(&above), ["dolní", "horní"]);
        let three = [
            monitor(0, 0, true),
            monitor(1920, 0, false),
            monitor(-1920, 0, false),
        ];
        assert_eq!(places(&three), ["prostřední", "pravá", "levá"]);
    }

    #[test]
    fn asked_monitor_is_found() {
        let two = [monitor(0, 0, true), monitor(1920, 0, false)];
        let one = [monitor(0, 0, true)];
        let pick =
            |which: Which, monitors: &[Monitor]| which.pick(monitors).map_err(|e| e.to_string());
        assert_eq!(pick(Which::All, &two), Ok(vec![0, 1]));
        assert_eq!(pick(Which::Front, &two), Ok(vec![0]));
        assert_eq!(pick(Which::Other, &two), Ok(vec![1]));
        assert_eq!(pick(Which::Number(2), &two), Ok(vec![1]));
        assert_eq!(pick(Which::Side("pravá"), &two), Ok(vec![1]));
        for (which, monitors, said) in [
            (
                Which::Number(3),
                &two[..],
                "Třetí obrazovku nemáte, připojené jsou 2.",
            ),
            (Which::Side("horní"), &two[..], "Horní obrazovku nemáte."),
            (Which::Number(2), &one[..], "Máte jen jednu obrazovku."),
            (Which::Other, &one[..], "Máte jen jednu obrazovku."),
        ] {
            assert_eq!(pick(which, monitors), Err(said.into()));
        }
    }

    #[test]
    fn monitor_questions_are_recognised() {
        use Which::{All, Front, Number, Other, Side};
        for (text, which) in [
            ("Co je na druhé obrazovce?", Number(2)),
            ("Co mám na levém monitoru?", Side("levá")),
            ("Co se děje na obrazovkách?", All),
            ("Co je na obou monitorech?", All),
            ("Podívej se na pravou obrazovku.", Side("pravá")),
            ("Co je na tom druhém monitoru?", Number(2)),
            ("Co je na ostatních monitorech?", Other),
            ("Co je na tomhle monitoru?", Front),
            ("Co je na té druhé obrazovce?", Number(2)),
            ("Co mám na mém levém monitoru?", Side("levá")),
            ("Co je na obou těch monitorech?", All),
            ("Popiš levý monitor.", Side("levá")),
            ("Na druhém monitoru mi popiš tu tabulku.", Number(2)),
        ] {
            assert_eq!(wanted(text), Some(Source::Monitors(which)), "{text}");
        }
        let mut taken = Vec::new();
        for text in [
            "Přesuň okno na druhý monitor.",
            "Zapni druhou obrazovku.",
            "Kolik stojí druhý monitor?",
            "Můj levý monitor je rozbitý.",
            "Který levný monitor bys doporučila na hraní?",
            "Který druh monitoru je na programování nejlepší?",
            "Co říkáš na druh monitoru IPS?",
            "Co mi doporučíš na druhý monitor?",
            "Co říkáš na levné monitory?",
            "Co říkáš na druhou obrazovku?",
            "Co je potřeba na připojení druhého monitoru?",
        ] {
            if let Some(Source::Monitors(which)) = wanted(text) {
                taken.push(format!("{text} -> {which:?}"));
            }
        }
        assert_eq!(taken, Vec::<String>::new());
    }

    #[test]
    fn store_app_is_known_by_what_is_inside_its_frame() {
        let shown = |listed: &str, inside: Option<&str>| {
            let inside = || {
                inside
                    .map(String::from)
                    .ok_or_else(|| anyhow::anyhow!("nevím"))
            };
            let app = win::program(listed.into(), inside);
            let closed = crate::screen::check_app(&app, false).is_err();
            (app, closed)
        };
        let frame = "applicationframehost";
        // Kalkulačka ze Store focení nebrání, Nastavení a neurčená aplikace dál ano.
        assert_eq!(
            shown(frame, Some("calculatorapp")),
            ("calculatorapp".into(), false)
        );
        assert_eq!(
            shown(frame, Some("systemsettings")),
            ("systemsettings".into(), true)
        );
        assert_eq!(shown(frame, None), (frame.into(), true));
        // Ostatní okna zůstávají, jak je hlásí seznam.
        assert_eq!(
            shown("bitwarden", Some("chrome")),
            ("bitwarden".into(), true)
        );
    }

    #[test]
    fn halves_cover_the_whole() {
        let picture = encode(&[90; 101 * 10 * 4], 101, 10).unwrap().0;
        let shot = Shot {
            picture,
            window: 7,
            app: "hra".into(),
            origin: (-100, 40),
            scale: 2.0,
        };
        let [left, right] = shot.halves();
        assert_eq!(left.picture.width + right.picture.width, 101);
        assert_eq!((left.picture.height, right.picture.height), (10, 10));
        assert_eq!(left.origin, (-100, 40));
        assert_eq!(right.origin, (0, 40));
        assert_eq!(decode(&right.picture.png).unwrap(), right.picture);
    }

    /// Věty ze sad pro měření jsou povely a otázky, pohled si je nesmí vzít.
    #[test]
    fn looking_does_not_take_other_sentences() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/mereni");
        let mut taken = Vec::new();
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "tsv") {
                continue;
            }
            for line in std::fs::read_to_string(path).unwrap().lines() {
                // Sada pro poznávání podle smyslu má i věty, které k pohledu patří.
                if line.ends_with("\tpohled") || line.starts_with('#') {
                    continue;
                }
                let sentence = line.split('\t').next().unwrap();
                let said = sentence.rsplit(" => ").next().unwrap();
                let czech = crate::mixed::to_czech(said);
                if wanted(czech.as_deref().unwrap_or(said)).is_some() {
                    taken.push(sentence.to_string());
                }
            }
        }
        taken.sort();
        // Ty dvě se obrazovky opravdu týkají.
        assert_eq!(
            taken,
            ["co je na obrazovce", "kolik stojí ta věc na co se dívám"]
        );
    }

    /// Potřebuje otevřenou zkušební stránku jako `uia::tests::page_is_read_and_used`.
    #[test]
    #[ignore = "fotí okno a hýbe myší"]
    fn page_is_seen_and_clicked() {
        use std::{thread::sleep, time::Duration};
        let front = || {
            crate::window::arrange(Some("Luna zkouska"), crate::tools::Place::Front).unwrap();
            sleep(Duration::from_millis(700));
            // Cizí okno se fotit nesmí, i kdyby se mezitím dostalo dopředu.
            let page = crate::closing::find_window("Luna zkouska").unwrap() as isize;
            assert_eq!(crate::uia::front().unwrap().0, page);
        };
        front();
        let (whole, start) = (shot(Frame::Window).unwrap(), std::time::Instant::now());
        let page = shot(Frame::ForClaude).unwrap();
        println!("{:?} {whole:?}\n{page:?}", start.elapsed());
        // Claude vidí celé okno i se záložkami a adresou.
        assert_eq!(page.origin, whole.origin);
        assert_eq!(decode(&page.picture.png).unwrap(), page.picture);
        if let Ok(file) = std::env::var("LUNA_OBRAZEK") {
            std::fs::write(file, &page.picture.png).unwrap();
        }
        let view = crate::uia::view().unwrap();
        let button = view
            .elements
            .iter()
            .find(|e| e.name.to_lowercase().contains("do košíku"))
            .unwrap();
        let on = |at: i32, origin: i32| (f64::from(at - origin) / page.scale) as u32;
        let (x, y) = (
            on(button.at.0, page.origin.0),
            on(button.at.1, page.origin.1),
        );
        let at = page.place(x, y).unwrap();
        let there = crate::uia::element_at(page.window, at).unwrap();
        assert_eq!(there.name, button.name);
        crate::uia::click_at(page.window, at, false).unwrap();
        sleep(Duration::from_millis(500));
        assert!(
            crate::uia::view()
                .unwrap()
                .listing()
                .contains("V košíku: 1")
        );
    }
}
