//! Pohled na obrazovku: co je vidět, co smí vidět Claude a na co se smí kliknout.

use super::*;
use crate::{
    labels::{self, Label},
    matcher::normalize,
    numbers,
    screen::Element,
};

/// Co kliknutí podle snímku udělalo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum After {
    Changed,
    Same,
    Unknown,
}

pub(super) const PRIVATE: Text = Text(
    "Hesla a platební údaje vyplňte prosím sám.",
    "Please fill in passwords and payment details yourself.",
);
pub(super) const VAULT: Text = Text(
    "správce hesel a peněženku otevírá jen uživatel",
    "only you can open the password manager and the wallet",
);
pub(super) const MOVED: Text = Text(
    "vepředu je mezitím jiné okno",
    "another window is in front now",
);
const CALM: Duration = Duration::from_millis(250);
/// Jak dlouho čísla u prvků čekají na výběr.
pub const NUMBERS_FOR: Duration = Duration::from_secs(15);
/// Kolik bodů se musí změnit. Blikající kurzor jich má pár desítek, rámeček výběru stovky.
const VISIBLE: usize = 120;

/// Jak se konci přetažení říká. Prvek bez názvu pozná uživatel jen podle druhu a čísla.
fn end_label(target: &Target, e: &Element) -> String {
    if !e.name.trim().is_empty() {
        return screen::short(&e.name, 60);
    }
    let kind = e.kind.name().now();
    match target {
        Target::Shown(n) => say!("{kind} bez názvu číslo {n}", "unnamed {kind} number {n}"),
        _ => say!("{kind} bez názvu", "unnamed {kind}"),
    }
}

impl Tools {
    /// Čerstvý pohled pro povel uživatele. Když se nepovede, starý se zahodí, ať se podle
    /// něj neklikne.
    pub(super) fn look(&self) -> Result<View> {
        self.device.step_aside()?;
        let view = self.device.view(false);
        *self.view.lock().unwrap() = view.as_ref().ok().cloned();
        view
    }

    /// Čerstvý pohled pro Clauda. Mezi souhlasem a čtením se mohlo okno změnit.
    pub(super) fn look_for_claude(&self) -> Result<View> {
        let view = self.device.view(true);
        *self.shown.lock().unwrap() = None;
        let view = view?;
        ensure!(
            self.shown_to_claude().as_ref() == Some(&view.app),
            "vepředu je mezitím jiné okno, to mi uživatel ukázat nedovolil" // jen česky: pro Clauda
        );
        *self.shown.lock().unwrap() = Some(view.clone());
        Ok(view)
    }

    pub(super) fn allow_terminal(&self) -> Result<()> {
        ensure!(
            self.db.store().get().terminal,
            "{}",
            say!(
                "příkazy v terminálu máte vypnuté v nastavení",
                "terminal commands are turned off in your settings"
            )
        );
        Ok(())
    }

    /// Terminál, ke kterému uživatel právě svolil. Svolení platí jednou.
    pub(super) fn asked_terminal(&self) -> Result<terminal::Place> {
        self.allow_terminal()?;
        let place = self.terminal.lock().unwrap().take();
        place.context(say!(
            "příkaz do terminálu nikdo nepovolil",
            "nobody allowed the terminal command"
        ))
    }

    /// Text terminálu pro místní model.
    pub fn terminal_text(&self) -> Result<String> {
        self.device.read_terminal(PAGE_FOR_SIGHT)
    }

    /// Dá dopředu, kam se má Luna podívat. `None`, když to není prohlížeč ani otevřená
    /// aplikace, `Some(false)`, když stránka otevřená není.
    pub fn go_inside(&self, to: &Inside) -> Option<Result<bool>> {
        if to.is_browser() || (to.place.is_empty() && to.page.is_some()) {
            return Some(self.device.browser(to.page.as_deref()));
        }
        (1..=to.place.len().min(3)).rev().find_map(|n| {
            let app = self.find_app(&to.place[..n].join(" ")).ok()?;
            self.device.arrange(Some(&app.name), Place::Front).ok()?;
            Some(match &to.page {
                Some(page) => self.device.browser(Some(page)),
                None => Ok(true),
            })
        })
    }

    /// Připojené monitory. Luna se předtím uklidí, ať je vidět, co je pod ní.
    pub fn monitors(&self) -> Result<Vec<Monitor>> {
        self.device.step_aside()?;
        self.device.monitors()
    }

    /// Tytéž bez uklízení. Snímek do telefonu fotí, co je vidět, a oknem v popředí nehýbe.
    pub fn monitors_unmoved(&self) -> Result<Vec<Monitor>> {
        self.device.monitors()
    }

    /// Otevřené programy a zátěž, bez titulků oken. Zátěž se zlomek vteřiny měří.
    pub fn computer_now(&self) -> crate::doing::Now {
        let mut others = self.device.open_apps();
        let front = (!others.is_empty()).then(|| others.remove(0));
        let mut now = crate::doing::Now {
            front,
            others,
            ..Default::default()
        };
        match self.device.load() {
            Ok(load) => {
                now.heavy = crate::pc::heaviest(&load);
                now.cpu = load.cpu.round() as u32;
                now.memory = (load.used, load.total);
            }
            Err(e) => crate::problem!("zátěž počítače: {e:#}"; "computer load: {e:#}"),
        }
        now
    }

    /// Zamčený počítač nebo hra přes celou obrazovku se nefotí.
    pub fn screen_hidden(&self) -> bool {
        self.device.fullscreen() || self.is_locked()
    }

    /// Co z jednoho monitoru dostane místní model: snímek, u terminálu v popředí jen text.
    pub fn monitor_view(&self, monitor: &Monitor) -> Result<(Vec<Picture>, String)> {
        if monitor.front && terminal::is_terminal(&self.device.front_app()?) {
            return Ok((Vec::new(), self.terminal_text()?));
        }
        let area = monitor.area;
        // Na širokém monitoru by po zmenšení drobné písmo zaniklo, jde proto po půlkách.
        let sharp = area.right - area.left > 2 * (area.bottom - area.top);
        let frame = Frame::Monitor {
            area,
            sharp,
            everything: false,
        };
        let shot = self.device.shot(frame)?;
        let pictures = if sharp {
            let halves = shot.halves().into_iter();
            halves
                .map(|half| Ok(crate::sight::smaller(&half.picture, LONGEST)?.0))
                .collect::<Result<_>>()?
        } else {
            vec![shot.picture]
        };
        Ok((pictures, String::new()))
    }

    /// Obrázek, na který se uživatel ptá, a text okna, pokud ho jde přečíst.
    pub fn picture(&self, source: &Source) -> Result<(Option<Picture>, String)> {
        if *source == Source::Window {
            self.device.step_aside()?;
        }
        // Snímek terminálu by ukázal i hesla a klíče, text se dá začernit.
        if *source == Source::Window && terminal::is_terminal(&self.device.front_app()?) {
            return Ok((None, self.terminal_text()?));
        }
        let (picture, page) = match source {
            Source::Window | Source::Screen => {
                let page = match self.device.view(false) {
                    Ok(view) if *source == Source::Window => view.listing_in(PAGE_FOR_SIGHT),
                    _ => String::new(),
                };
                let frame = match source {
                    Source::Screen => Frame::Screen,
                    _ => Frame::Window,
                };
                let shot = self.device.shot(frame)?;
                (shot.picture, page)
            }
            Source::Monitors(_) => bail!(say!(
                "monitory se popisují po jednom",
                "monitors are described one at a time"
            )),
            Source::Clipboard => (self.device.picture(None)?, String::new()),
            Source::File(name) => {
                let path = self.device.find_file(name)?;
                (self.device.picture(Some(&path))?, String::new())
            }
        };
        Ok((Some(picture), page))
    }

    /// Nový snímek pro Clauda. Okno s vyplněnou kartou nebo číslem účtu se nefotí.
    pub(super) fn shoot_for_claude(&self) -> Result<String> {
        *self.shot.lock().unwrap() = None;
        self.check_window(&self.device.front_app()?, true)?;
        // Jinak než ze snímku se dá poznat jen to, co má popisky.
        if let Ok(view) = self.device.view(true) {
            ensure!(
                !view.elements.iter().any(screen::holds_private),
                "v okně jsou platební nebo jiné soukromé údaje, snímek ti nedám" // jen česky: pro Clauda
            );
        }
        let shot = self.device.shot(Frame::ForClaude)?;
        self.check_window(&shot.app, true)?;
        let said = format!(
            "Snímek okna {}, {} × {} bodů.", // jen česky: pro Clauda
            shot.app, shot.picture.width, shot.picture.height
        );
        *self.picture.lock().unwrap() = Some(shot.picture.clone());
        *self.shot.lock().unwrap() = Some(shot);
        Ok(said)
    }

    /// Podrobný snímek okna vepředu pro místní model, z počítače neodchází.
    pub fn shoot_for_local(&self) -> Result<(Shot, Vec<Label>)> {
        self.device.step_aside()?;
        let shot = self.device.shot(Frame::Sharp)?;
        // Bez nápisů se hledá jen podle obrázku.
        let read = self.device.read(&shot.picture);
        let read = read.inspect_err(|e| {
            crate::problem!(
                "nápisy na snímku: {e:#}";
                "labels on the screenshot: {e:#}"
            )
        });
        let view = self.device.view(false);
        let elements = view.map(|v| v.elements).unwrap_or_default();
        let labels = labels::join(read.unwrap_or_default(), &elements, &shot);
        Ok((shot, labels))
    }

    /// Ukáže myší místo, které našel místní model, a řekne, na co se má před kliknutím
    /// zeptat. Model se občas splete, bez otázky se proto klikne jen tam, kde okno samo
    /// potvrdí, že to je ono.
    pub fn point(&self, shot: &Shot, at: (i32, i32), what: &str) -> Result<Rule> {
        self.check_window(&shot.app, false)?;
        let there = self.device.element_at(shot.window, at);
        if let Some(e) = &there {
            ensure!(
                !e.secret && !screen::is_vault(&e.name),
                "{}",
                say!(
                    "na hesla a správce hesel neklikám",
                    "I don't click on passwords or password managers"
                )
            );
        }
        self.device.point(shot.window, at)?;
        let rule = policy::judge_place(what, there.as_ref(), &shot.app, true);
        let same = |e: &Element| normalize(&e.name) == normalize(what);
        Ok(match rule {
            Rule::Allow if !there.as_ref().is_some_and(same) => Rule::Ask(say!(
                "Mám kliknout sem, kam ukazuje myš?",
                "Should I click here, where the mouse is pointing?"
            )),
            rule => rule,
        })
    }

    /// Klikne na místo, které uživatel viděl a potvrdil, a podívá se, jestli to něco udělalo.
    pub fn click_pointed(&self, shot: &Shot, at: (i32, i32), double: bool) -> Result<After> {
        self.check_window(&shot.app, false)?;
        ensure!(
            self.device.front_window()?.0 == shot.window,
            "{}",
            MOVED.now()
        );
        // V okně, které se hýbe samo, se následek kliknutí poznat nedá.
        let before = self.device.shot(Frame::Fine).ok();
        std::thread::sleep(CALM);
        let calm = self.differs(before.as_ref()) == Some(false);
        self.touching(|| self.device.click_at(shot.window, at, double))?;
        self.db.record("akce", "Kliknuto podle snímku."); // jen česky: do záznamu
        for _ in 0..8 {
            std::thread::sleep(CALM);
            match self.differs(before.as_ref()) {
                _ if !calm => return Ok(After::Unknown),
                Some(true) => return Ok(After::Changed),
                Some(false) => {}
                None => return Ok(After::Unknown),
            }
        }
        Ok(After::Same)
    }

    /// Vypadá okno jinak než na snímku? `None`, když se to porovnat nedá.
    fn differs(&self, before: Option<&Shot>) -> Option<bool> {
        let before = before?;
        let now = self.device.shot(Frame::Fine).ok()?;
        if now.window != before.window {
            return Some(true);
        }
        let changed = crate::sight::changed(&before.picture, &now.picture).ok()?;
        Some(changed >= VISIBLE)
    }

    /// Obrázek k výsledku nástroje, pokud nějaký je.
    pub fn take_picture(&self) -> Option<Picture> {
        self.picture.lock().unwrap().take()
    }

    /// Pravidla pro kliknutí podle snímku. Co Claude tvrdí, ověřuje popisek toho místa.
    pub(super) fn click_rule(&self, x: u32, y: u32, what: &str) -> Rule {
        let shot = self.shot.lock().unwrap().clone();
        // Bez snímku a mimo něj odmítne až provedení.
        let Some((shot, at)) = shot.and_then(|s| s.place(x, y).ok().map(|at| (s, at))) else {
            return Rule::Allow;
        };
        let there = self.device.element_at(shot.window, at);
        policy::judge_place(what, there.as_ref(), &shot.app, *self.blind.lock().unwrap())
    }

    /// Ukáže čísla u prvků okna vepředu a vrátí, co k tomu říct.
    pub(super) fn show_numbers(&self) -> Result<String> {
        self.hide_numbers();
        let view = self.look()?;
        self.check_window(&view.app, false)?;
        let (tags, more) = numbers::pick(&view);
        if tags.is_empty() {
            return Ok(say!(
                "V tomhle okně žádná tlačítka nevidím.",
                "I don't see any buttons in this window."
            ));
        }
        let open = Arc::new(AtomicBool::new(true));
        // Název okna s čísly je v jazyce aplikace, ne v řeči věty.
        crate::reply::within(self.db.store().get().jazyk, || {
            self.device.show_numbers(&view, &tags, Arc::clone(&open))
        })?;
        *self.numbered.lock().unwrap() = Some(Numbered {
            view,
            tags,
            open,
            until: Instant::now() + NUMBERS_FOR,
        });
        Ok(match more {
            true => Text("Očíslovala jsem prvních 99.", "I numbered the first 99."),
            false => Text("Řekněte číslo.", "Say a number."),
        }
        .now()
        .into())
    }

    /// Jsou čísla u prvků vidět? Když jejich čas uplynul, schová je.
    pub fn numbers_shown(&self) -> bool {
        self.numbered.lock().unwrap().as_ref().is_some_and(|n| {
            if n.until <= Instant::now() {
                n.open.store(false, Ordering::Relaxed);
            }
            n.open.load(Ordering::Relaxed)
        })
    }

    /// Schová štítky. Číslo, které už uživatel řekl, platí dál.
    pub fn hide_numbers(&self) {
        if let Some(numbered) = &*self.numbered.lock().unwrap() {
            numbered.open.store(false, Ordering::Relaxed);
        }
    }

    pub fn has_number(&self, n: usize) -> bool {
        self.numbered_element(n).is_some()
    }

    /// Kolikátý prvek pohledu má štítek s tímto číslem.
    fn numbered_element(&self, n: usize) -> Option<usize> {
        let numbered = self.numbered.lock().unwrap();
        let tag = numbered.as_ref()?.tags.iter().find(|t| t.number == n)?;
        Some(tag.element)
    }

    /// Pohled, ve kterém se hledají jména z akce: ten s čísly, když je v ní i číslo, jinak
    /// čerstvý.
    pub(super) fn look_for(&self, action: &Action) -> Result<View> {
        if !action.is_by_number() {
            return self.look();
        }
        let numbered = self.numbered.lock().unwrap();
        let numbered = numbered.as_ref().context(say!(
            "čísla už nejsou vidět",
            "the numbers are no longer visible"
        ))?;
        Ok(numbered.view.clone())
    }

    /// Pohled, ke kterému cíl patří.
    fn seen(&self, target: &Target) -> std::result::Result<View, String> {
        let view = match target {
            Target::Named(_) | Target::Mine(_) => self.view.lock().unwrap().clone(),
            Target::Number(_) => self.shown.lock().unwrap().clone(),
            Target::Shown(_) => {
                let numbered = self.numbered.lock().unwrap();
                numbered.as_ref().map(|n| n.view.clone())
            }
        };
        view.ok_or_else(|| {
            say!(
                "Nejdřív se musím podívat na obrazovku.",
                "I have to look at the screen first."
            )
        })
    }

    /// Prvek v posledním pohledu. Chyba je věta pro uživatele.
    pub(super) fn element(
        &self,
        target: &Target,
        field: bool,
    ) -> std::result::Result<(View, usize), String> {
        let view = self.seen(target)?;
        let index = self.index_in(&view, target, field)?;
        Ok((view, index))
    }

    /// Oba konce přetažení v jednom pohledu. Chyba je věta pro uživatele.
    pub(super) fn ends(
        &self,
        from: &Target,
        to: &Target,
    ) -> std::result::Result<(View, usize, usize), String> {
        let numbered = matches!(to, Target::Shown(_));
        let view = self.seen(if numbered { to } else { from })?;
        let start = self.index_in(&view, from, false)?;
        let end = self.index_in(&view, to, false)?;
        if start == end {
            let name = end_label(from, &view.elements[start]);
            return Err(say!(
                "Na obrazovce vidím jen jedno „{name}“.",
                "I see only one “{name}” on the screen."
            ));
        }
        Ok((view, start, end))
    }

    /// Smí Luna v okně vepředu mačkat klávesy a hýbat myší?
    pub(super) fn check_hands(&self) -> Result<()> {
        self.device.step_aside()?;
        self.check_window(&self.device.front_app()?, false)?;
        let focused = self.device.focused();
        if focused.is_ok_and(|e| screen::is_private_field(&e)) {
            bail!(Told(PRIVATE.now().into()));
        }
        Ok(())
    }

    /// Na tyhle prvky myš nesmí, ani když je uživatel jmenuje.
    pub(super) fn check_element(&self, e: &Element) -> Result<()> {
        ensure!(!screen::is_vault(&e.name), "{}", VAULT.now());
        if e.kind.is_target(true) && screen::is_private_field(e) {
            bail!(Told(PRIVATE.now().into()));
        }
        Ok(())
    }

    /// Zapamatuje si okno, na které se Luna zeptá. `None`, když v něm nic nesmí, důvod řekne
    /// až provedení.
    fn ask_about_window(&self) -> Option<String> {
        *self.asked.lock().unwrap() = None;
        self.check_hands().ok()?;
        let front = self.device.front_window().ok()?;
        let app = front.1.clone();
        *self.asked.lock().unwrap() = Some(front);
        Some(app)
    }

    /// Je vepředu pořád okno, ke kterému uživatel svolil? Svolení platí jednou.
    pub(super) fn check_asked(&self) -> Result<()> {
        let asked = self.asked.lock().unwrap().take();
        ensure!(
            asked.is_some() && asked == self.device.front_window().ok(),
            "{}",
            MOVED.now()
        );
        Ok(())
    }

    /// Pravidla pro klikání a psaní. Rozhoduje, co je na obrazovce, ne co tvrdí model.
    pub(super) fn screen_rule(&self, action: &Action) -> Rule {
        let (target, field) = match action {
            Action::ClickAt { x, y, what, .. } => return self.click_rule(*x, *y, what),
            Action::WriteHere { text, submit } => {
                let page = self.device.view(false).ok();
                let focused = self.device.focused().ok();
                if *submit
                    && let firm @ Rule::Firm(_) =
                        policy::judge_enter(focused.as_ref(), page.as_ref(), true)
                {
                    return firm;
                }
                let send = match *submit {
                    true => Text(" a odeslat", " and send it").now(),
                    false => "",
                };
                let text = screen::short(text, 200);
                return Rule::Ask(say!(
                    "Mám napsat: {text}{send}?",
                    "Should I type: {text}{send}?"
                ));
            }
            Action::TabForClaude(Tabs::Close(which)) => {
                return match self.tab_order(which.as_ref()) {
                    Ok((_, name)) => Rule::Ask(say!(
                        "Mám zavřít záložku „{}“?",
                        "Should I close the tab “{}”?",
                        screen::short(&name, 60)
                    )),
                    Err(_) => Rule::Allow,
                };
            }
            Action::Shortcut(_) | Action::RightClick(None) => return Rule::Allow,
            // Jen se dívá a kreslí přes okno.
            Action::ShowNumbers | Action::HideNumbers => return Rule::Allow,
            Action::RightClick(Some(_)) => {
                // Nic nespustí, jen otevře nabídku. Provedení ale potřebuje čerstvý pohled.
                let _ = self.look_for(action);
                return Rule::Allow;
            }
            Action::Keys(chord) => {
                let app = self.ask_about_window();
                return app.map_or(Rule::Allow, |app| policy::judge_keys(chord, &app));
            }
            Action::Drag { from, to } => {
                if self.ask_about_window().is_none() || self.look_for(action).is_err() {
                    return Rule::Allow;
                }
                // Co se nenašlo, ohlásí až provedení.
                return self
                    .ends(from, to)
                    .map_or(Rule::Allow, |(view, start, end)| {
                        let from = end_label(from, &view.elements[start]);
                        let to = end_label(to, &view.elements[end]);
                        Rule::Ask(say!(
                            "Mám přetáhnout {from} na {to}?",
                            "Should I drag {from} to {to}?"
                        ))
                    });
            }
            Action::Click(target) => (target, false),
            Action::Write {
                field: Some(target),
                ..
            } => (target, true),
            Action::KeyForClaude(PageKey::Enter) => {
                // Od posledního výpisu se stránka mohla změnit. Čísla z něj platí dál.
                let page = self.device.view(false).ok();
                return policy::judge_enter(
                    self.device.focused().ok().as_ref(),
                    page.as_ref(),
                    true,
                );
            }
            Action::PressKey(PageKey::Enter)
            | Action::Write {
                field: None,
                submit: true,
                ..
            } => {
                let page = self.look().ok();
                return policy::judge_enter(
                    self.device.focused().ok().as_ref(),
                    page.as_ref(),
                    false,
                );
            }
            _ => return Rule::Allow,
        };
        // Jméno řekl uživatel teď, takže se hledá v čerstvém pohledu.
        if matches!(target, Target::Named(_)) && self.look().is_err() {
            return Rule::Allow;
        }
        // Co se nenašlo, ohlásí až provedení.
        let Ok((view, index)) = self.element(target, field) else {
            return Rule::Allow;
        };
        policy::judge_screen(action, &view.elements[index], &view)
    }

    /// Kolikátá je záložka s číslem z Claudova výpisu a jak se jmenuje.
    pub(super) fn tab_order(&self, which: Option<&Which>) -> Result<(usize, String)> {
        let shown = self.shown.lock().unwrap();
        let view = shown
            .as_ref()
            .context("nejdřív si okno přečti přes read_screen")?; // jen česky: pro Clauda
        view.tab_order(match which {
            Some(Which::At(number)) => Some(*number),
            _ => None,
        })
        .context("záložka s tímto číslem ve výpisu není") // jen česky: pro Clauda
    }

    /// Pohled pro místní model. `settle` počká, až se okno po akci ustálí.
    pub fn look_for_local(&self, settle: bool) -> Result<View> {
        self.device.step_aside()?;
        let view = self.device.view(settle);
        *self.view.lock().unwrap() = view.as_ref().ok().cloned();
        view
    }

    /// Dá dopředu prohlížeč, pokud už tam není.
    pub fn go_to_browser(&self) -> Result<()> {
        self.device.step_aside()?;
        if !screen::is_browser(&self.device.front_app()?) {
            self.device.browser(None)?;
        }
        Ok(())
    }

    pub fn has_tab(&self, name: &str) -> bool {
        self.device.has_tab(name)
    }

    /// Než se Claude podívá do okna, uhne Lunin vlastní terminál.
    pub fn step_aside(&self) -> Result<()> {
        self.device.step_aside()
    }

    /// Píše se do vyhledávání něco, co řekl sám uživatel?
    pub fn is_plain_search(&self, action: &Action, asked: &str) -> bool {
        let Action::Write {
            field: Some(target),
            text,
            ..
        } = action
        else {
            return false;
        };
        self.element(target, true).is_ok_and(|(view, i)| {
            screen::is_search(&view.elements[i]) && screen::is_from_user(text, asked)
        })
    }

    /// Výsledek pro Clauda je nový výpis, uživateli stačí slovo.
    pub(super) fn after_action(&self, claude: bool) -> Result<String> {
        if !claude {
            return Ok(DONE.now().into());
        }
        Ok(match self.look_for_claude() {
            Ok(view) => format!("Hotovo.\n{}", view.listing()), // jen česky: pro Clauda
            Err(_) => "Hotovo. Vepředu je teď jiné okno, přečti ho znovu.".into(), // jen česky: pro Clauda
        })
    }

    /// Po kliknutí podle snímku Claude potřebuje vidět, co se změnilo.
    pub(super) fn after_look(&self) -> String {
        match self.shoot_for_claude() {
            Ok(said) => format!("Hotovo. {said}"), // jen česky: pro Clauda
            Err(e) => format!("Hotovo, ale nový snímek nemám: {e:#}."), // jen česky: pro Clauda
        }
    }

    /// Pohled musí patřit programu, který je vepředu teď, ne před otázkou na svolení.
    pub(super) fn check_view(&self, view: &View, claude: bool) -> Result<()> {
        let app = self.device.front_app()?;
        self.check_window(&app, claude)?;
        ensure!(app == view.app, "{}", MOVED.now());
        Ok(())
    }

    /// Smí se v okně, do kterého akce míří, vůbec něco dělat?
    pub(super) fn check_window(&self, app: &str, claude: bool) -> Result<()> {
        screen::check_app(app, claude)?;
        ensure!(
            !claude || self.shown_to_claude().as_deref() == Some(app),
            "vepředu je jiné okno, nejdřív ho přečti přes read_screen" // jen česky: pro Clauda
        );
        Ok(())
    }

    /// Kolikátý prvek pohledu to je. Chyba je věta pro uživatele.
    fn index_in(
        &self,
        view: &View,
        target: &Target,
        field: bool,
    ) -> std::result::Result<usize, String> {
        let wanted = |k: Kind| k.is_target(field);
        let index = match target {
            Target::Number(n) | Target::Mine(n) => *n,
            Target::Shown(n) => self
                .numbered_element(*n)
                .ok_or_else(|| say!("Číslo {n} tu není.", "There is no number {n} here."))?,
            Target::Named(name) => match view.find(name, wanted) {
                Found::One(index) => index,
                Found::Several(names) => {
                    return Err(say!(
                        "Vidím jich víc: {}. Kterou myslíte?",
                        "I see more of them: {}. Which one do you mean?",
                        names.join("; ")
                    ));
                }
                Found::None => {
                    return Err(say!(
                        "„{name}“ na obrazovce nevidím.",
                        "I don't see “{name}” on the screen."
                    ));
                }
            },
        };
        match view.elements.get(index) {
            Some(e) if wanted(e.kind) => Ok(index),
            _ => Err(say!(
                "Prvek s tímto číslem ve výpisu není.",
                "There is no element with this number in the listing."
            )),
        }
    }
}
