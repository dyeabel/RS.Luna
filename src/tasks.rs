//! Úkoly: co je potřeba udělat, do kdy, jak je to důležité a kam to patří.

mod reading;

pub use reading::{
    Category, Due, Every, Filter, Priority, Said, Unit, has_more_days, is_property, read, today,
    with_date,
};

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    db::Db,
    matcher::{normalize, word_similarity},
    say,
    shelf::{Shelf, new_id},
    undo::Change,
};

const MAX: usize = 500;
const MAX_FILES: usize = 10;
/// Změny, po kterých úkol zmizí.
const REMOVES: &[&str] = &["smazat", "smaz", "zrusit", "zrus"];

/// Přijde uživatel touhle změnou o úkol nebo o jeho znění?
pub fn loses(change: &str) -> bool {
    change.split(',').any(|part| {
        let words = normalize(part).join(" ");
        REMOVES.contains(&words.as_str()) || words.starts_with("prejmenuj")
    })
}

/// Kolik splněných úkolů se pamatuje kvůli projektům a zařazování.
const MAX_DONE: usize = 2000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    /// U opakovaného i s proměnnými, viz [`Task::title`].
    pub text: String,
    /// Kdy se zapsal, v sekundách místního času. Zároveň číslo úkolu, takže je pokaždé jiné.
    pub od: i64,
    #[serde(default)]
    pub priorita: Priority,
    #[serde(default)]
    pub kategorie: Category,
    /// Kategorii určil uživatel, ne odhad.
    #[serde(default)]
    pub potvrzena: bool,
    /// Den od roku 1970.
    #[serde(default)]
    pub termin: Option<i64>,
    #[serde(default)]
    pub opakovani: Option<Every>,
    /// Termín, od kterého se opakování počítá.
    #[serde(default)]
    pub poprve: Option<i64>,
    /// Kolikrát už se opakovaný úkol splnil.
    #[serde(default)]
    pub splneno: u32,
    #[serde(default)]
    pub projekt: Option<String>,
    /// Cesty k souborům.
    #[serde(default)]
    pub prilohy: Vec<String>,
}

impl Task {
    /// Znění s doplněnými proměnnými.
    pub fn title(&self) -> String {
        let day = self.termin.unwrap_or(self.od.div_euclid(DAY));
        reading::expand(&self.text, day, self.splneno)
    }

    pub fn is_late(&self, today: i64) -> bool {
        self.termin.is_some_and(|d| d < today)
    }

    /// Termín slovy, prázdné bez něj.
    pub fn due_words(&self, today: i64) -> String {
        let Some(day) = self.termin else {
            return String::new();
        };
        let at = Now::from_stamp(day * DAY);
        match day - today {
            ..0 => {
                let date = at.day_and_month();
                say!("po termínu od {date}", "overdue since {date}")
            }
            0 => say!("dnes", "today"),
            1 => say!("zítra", "tomorrow"),
            2..=6 => {
                let name = at.weekday_4();
                let v = if matches!(at.weekday, 3 | 4) {
                    "ve"
                } else {
                    "v"
                };
                // jiné údaje: česká předložka
                say!("{v} {name}", "on {name}")
            }
            _ => at.day_and_month(),
        }
    }

    pub(crate) fn spoken(&self, today: i64) -> String {
        let mut out = self.title();
        if self.priorita == Priority::Vysoka {
            out += &say!(", důležité", ", important");
        }
        let due = self.due_words(today);
        if !due.is_empty() {
            out += &format!(", {due}");
        }
        out
    }

    /// Co hoří, je první.
    fn order(&self, today: i64) -> (bool, Priority, i64, i64) {
        let soon = self.termin.is_some_and(|d| d <= today);
        (
            !soon,
            self.priorita,
            self.termin.unwrap_or(i64::MAX),
            self.od,
        )
    }

    fn matches(&self, filter: &Filter, today: i64) -> bool {
        let due = match filter.due {
            None => true,
            Some(Due::Today) => self.termin.is_some_and(|d| d <= today),
            Some(Due::Week) => self.termin.is_some_and(|d| d <= today + 6),
            Some(Due::Late) => self.is_late(today),
            Some(Due::Never) => self.termin.is_none(),
        };
        // Opakovaný úkol patří i do dnů po svém termínu.
        let is_on = |day: i64| {
            self.termin.is_some_and(|due| {
                let first = self.poprve.unwrap_or(due);
                let again = |every: Every| due < day && every.next(first, day - 1) == day;
                due == day || self.opakovani.is_some_and(again)
            })
        };
        let words = normalize(&filter.words);
        due && filter.day.is_none_or(is_on)
            && filter.category.is_none_or(|c| c == self.kategorie)
            && filter.priority.is_none_or(|p| p == self.priorita)
            && filter.project.as_ref().is_none_or(|p| self.is_in(p))
            && (!filter.files || !self.prilohy.is_empty())
            && (!filter.repeating || self.opakovani.is_some())
            && (words.is_empty() || covers(&words, &normalize(&self.title())))
    }

    pub fn is_in(&self, project: &str) -> bool {
        self.projekt
            .as_ref()
            .is_some_and(|p| normalize(p) == normalize(project))
    }
}

/// „Každé pondělí“ podle dne od roku 1970.
fn every_weekday(day: i64) -> String {
    let at = Now::from_stamp(day * DAY);
    let every = match at.weekday {
        0 | 3 | 6 => say!("každou", "every"),
        1 | 2 => say!("každé", "every"),
        _ => say!("každý", "every"),
    };
    format!("{every} {}", at.weekday_4())
}

/// Splněný úkol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub text: String,
    /// Číslo úkolu a pořadí splnění, podle nich se pozná při vracení.
    od: i64,
    splneno: u32,
    pub kdy: i64,
    pub kategorie: Category,
    #[serde(default)]
    potvrzena: bool,
    #[serde(default)]
    pub projekt: Option<String>,
}

/// Jsou všechna hledaná slova v textu, třeba jinak skloňovaná?
pub fn covers(wanted: &[String], text: &[String]) -> bool {
    wanted.iter().all(|w| {
        text.iter().any(|t| {
            word_similarity(w, t) > 0.0
                || (w.len() >= 4 && t.len() >= 4 && w.get(..4) == t.get(..4))
        })
    })
}

/// Co řeč našla v seznamu.
pub enum Hit {
    None,
    One(usize),
    Many(Vec<usize>),
}

/// Najde položku podle slov. Přesný název má přednost.
pub fn pick(query: &str, names: &[String]) -> Hit {
    let wanted = normalize(query);
    if wanted.is_empty() {
        return Hit::None;
    }
    let names: Vec<Vec<String>> = names.iter().map(|n| normalize(n)).collect();
    if let Some(exact) = names.iter().position(|n| *n == wanted) {
        return Hit::One(exact);
    }
    let hits: Vec<usize> = (0..names.len())
        .filter(|i| covers(&wanted, &names[*i]))
        .collect();
    match hits.as_slice() {
        [] => Hit::None,
        [one] => Hit::One(*one),
        many => Hit::Many(many.to_vec()),
    }
}

pub struct Tasks {
    list: Shelf<Task>,
    done: Shelf<Done>,
}

impl Tasks {
    pub fn open(db: Db) -> Result<Self> {
        Ok(Self {
            list: Shelf::open(db.clone(), "ukoly")?,
            done: Shelf::open(db, "ukoly_hotove")?,
        })
    }

    /// Přidá úkol i s vlastnostmi, které ve větě zazněly, viz [`read`].
    pub fn add(&self, text: &str) -> Result<String> {
        self.add_at(text, Now::local())
    }

    pub(crate) fn add_at(&self, text: &str, now: Now) -> Result<String> {
        let said = read(text, now);
        ensure!(
            !said.text.is_empty(),
            say!("úkol je prázdný", "the task is empty")
        );
        ensure!(
            said.text.chars().count() <= 300,
            say!("úkol je příliš dlouhý", "the task is too long")
        );
        let known = self.known();
        self.list.change(|list| {
            ensure!(
                list.len() < MAX,
                say!(
                    "úkolů je už příliš mnoho",
                    "there are too many tasks already"
                )
            );
            if let Some(same) = list
                .iter()
                .find(|t| normalize(&t.text) == normalize(&said.text))
            {
                let title = same.title();
                return Ok(say!(
                    "Úkol „{title}“ už máte.",
                    "You already have the task “{title}”."
                ));
            }
            let task = Task {
                kategorie: said
                    .category
                    .unwrap_or_else(|| Category::guess(&said.text, &known)),
                potvrzena: said.category.is_some(),
                text: said.text,
                od: new_id(now.stamp(), list.iter().map(|t| t.od)),
                priorita: said.priority.unwrap_or_default(),
                termin: said.due,
                poprve: said.every.and(said.due),
                opakovani: said.every,
                splneno: 0,
                projekt: said.project,
                prilohy: Vec::new(),
            };
            let mut answer = match task.opakovani {
                None => say!(
                    "Přidávám úkol: {}",
                    "Task added: {}",
                    task.spoken(today(now))
                ),
                Some(every) => {
                    let weekly = every.po <= 1 && every.jednotka == Unit::Tyden && said.dated;
                    let daily =
                        every.po <= 1 && matches!(every.jednotka, Unit::Den | Unit::Pracovni);
                    let often = match task.termin.filter(|_| weekly) {
                        Some(day) => every_weekday(day),
                        None => every.name(),
                    };
                    // Kdy to bude poprvé, z „každého pondělí“ a „každého dne“ plyne.
                    let shown = Task {
                        termin: task.termin.filter(|_| !weekly && !(daily && !said.dated)),
                        text: task.title(),
                        ..task.clone()
                    };
                    let shown = shown.spoken(today(now));
                    say!(
                        "Opakovaný úkol: {shown}, {often}",
                        "Recurring task: {shown}, {often}"
                    )
                }
            };
            if let Some(project) = &task.projekt {
                answer += &say!(", projekt {project}", ", project {project}");
            }
            answer += ".";
            if task.kategorie != Category::default() {
                let category = task.kategorie.name();
                answer += &say!(" Kategorie {category}.", " Category: {category}.");
            }
            list.push(task);
            Ok(answer)
        })
    }

    /// Úkoly, u kterých kategorii určil uživatel.
    fn known(&self) -> Vec<(String, Category)> {
        let done = self.done.all().into_iter().filter(|d| d.potvrzena);
        let open = self.list.all().into_iter().filter(|t| t.potvrzena);
        done.map(|d| (d.text, d.kategorie))
            .chain(open.map(|t| (t.text, t.kategorie)))
            .collect()
    }

    pub fn all(&self) -> Vec<Task> {
        self.list.all()
    }

    pub fn done_list(&self) -> Vec<Done> {
        self.done.all()
    }

    /// Vybrané úkoly, co hoří první.
    pub fn filtered(&self, filter: &Filter, now: Now) -> Vec<Task> {
        let today = today(now);
        let mut list = self.list.all();
        list.retain(|t| t.matches(filter, today));
        list.sort_by_key(|t| t.order(today));
        list
    }

    /// Vrátí dřívější změnu. Vrácené splnění zmizí i ze splněných.
    pub fn put_back(&self, change: &Change<Task>) -> Result<()> {
        let before = self.list.all();
        self.list.put_back(change)?;
        self.list.change(|list| {
            list.sort_by_key(|t| t.od);
            Ok(())
        })?;
        let now = self.list.all();
        self.done.change(|done| {
            done.retain(|d| {
                let was_done = |list: &[Task]| {
                    list.iter()
                        .find(|t| t.od == d.od)
                        .is_none_or(|t| t.splneno > d.splneno)
                };
                !was_done(&before) || was_done(&now)
            });
            Ok(())
        })
    }

    pub fn count(&self) -> usize {
        self.list.count()
    }

    pub fn spoken(&self) -> String {
        self.spoken_only(&Filter::default(), Now::local())
    }

    pub fn spoken_only(&self, filter: &Filter, now: Now) -> String {
        let list = self.filtered(filter, now);
        if list.is_empty() {
            return match filter.is_empty() {
                true => say!("Žádné úkoly nemáte.", "You have no tasks."),
                false => say!("Žádný takový úkol nemáte.", "You have no such task."),
            };
        }
        let texts: Vec<_> = list.iter().take(6).map(|t| t.spoken(today(now))).collect();
        let more = match list.len().saturating_sub(6) {
            0 => String::new(),
            n => say!(" A ještě další: {n}.", " And {n} more."),
        };
        let texts = texts.join("; ");
        say!("Úkoly: {texts}.{more}", "Tasks: {texts}.{more}")
    }

    /// Do ranního přehledu: co hoří, a kolik je toho dál.
    pub fn brief(&self, now: Now) -> String {
        let mut burning = self.filtered(&Filter::default(), now);
        let all = burning.len();
        burning.retain(|t| {
            t.termin.is_some_and(|d| d <= today(now)) || t.priorita == Priority::Vysoka
        });
        if burning.is_empty() {
            return self.spoken_only(&Filter::default(), now);
        }
        let texts: Vec<_> = burning
            .iter()
            .take(6)
            .map(|t| t.spoken(today(now)))
            .collect();
        let more = match all - texts.len() {
            0 => String::new(),
            n => say!(" Dalších úkolů: {n}.", " Other tasks: {n}."),
        };
        let texts = texts.join("; ");
        say!("Nejdřív: {texts}.{more}", "First: {texts}.{more}")
    }

    /// Číslo úkolu podle slov, nebo co na to říct.
    fn find(&self, query: &str) -> std::result::Result<i64, String> {
        let list = self.list.all();
        let names: Vec<String> = list.iter().map(Task::title).collect();
        match pick(query, &names) {
            _ if list.is_empty() => Err(say!("Žádné úkoly nemáte.", "You have no tasks.")),
            Hit::None => Err(say!(
                "Úkol „{query}“ nemám.",
                "I don't have the task “{query}”."
            )),
            Hit::One(i) => Ok(list[i].od),
            Hit::Many(which) => {
                let texts: Vec<_> = which.iter().take(4).map(|i| names[*i].as_str()).collect();
                let texts = texts.join("; ");
                Err(say!(
                    "Je jich víc, řekněte který: {texts}.",
                    "There are more of them, say which one: {texts}."
                ))
            }
        }
    }

    /// Odškrtne úkol podle slov z jeho textu.
    pub fn done(&self, query: &str) -> Result<String> {
        match self.find(query) {
            Ok(id) => self.finish(id, Now::local()),
            Err(answer) => Ok(answer),
        }
    }

    /// Odškrtne úkol. Opakovaný se jen posune na další termín.
    pub fn finish(&self, id: i64, now: Now) -> Result<String> {
        let (gone, answer) = self.list.change(|list| {
            let Some(at) = list.iter().position(|t| t.od == id) else {
                bail!(say!(
                    "úkol už v seznamu není",
                    "the task is no longer on the list"
                ));
            };
            let gone = list[at].clone();
            let title = gone.title();
            if let Some(every) = gone.opakovani {
                let first = gone.poprve.or(gone.termin).unwrap_or(today(now));
                let after = today(now).max(gone.termin.unwrap_or(i64::MIN));
                let task = &mut list[at];
                task.termin = Some(every.next(first, after));
                task.splneno += 1;
                let next = task.due_words(today(now));
                return Ok((
                    gone,
                    say!(
                        "Hotovo: {title}. Příště {next}.",
                        "Done: {title}. Next time {next}."
                    ),
                ));
            }
            list.remove(at);
            let left = match list.len() {
                0 => say!("Tím je seznam prázdný.", "The list is now empty."),
                n => say!("Zbývá {n}.", "{n} left."),
            };
            Ok((
                gone,
                say!("Hotovo: {title}. {left}", "Done: {title}. {left}"),
            ))
        })?;
        self.done.change(|done| {
            done.push(Done {
                text: gone.title(),
                od: gone.od,
                splneno: gone.splneno,
                kdy: now.stamp(),
                kategorie: gone.kategorie,
                potvrzena: gone.potvrzena,
                projekt: gone.projekt,
            });
            let old = done.len().saturating_sub(MAX_DONE);
            done.drain(..old);
            Ok(())
        })?;
        Ok(answer)
    }

    /// Změní úkol slovy: „důležité, do pátku“, „bez termínu“, „přejmenuj na …“, „smazat“.
    pub fn edit(&self, query: &str, change: &str) -> Result<String> {
        match self.find(query) {
            Ok(id) => self.edit_id(id, change, Now::local()),
            Err(answer) => Ok(answer),
        }
    }

    pub fn edit_id(&self, id: i64, change: &str, now: Now) -> Result<String> {
        self.list.change(|list| {
            let Some(at) = list.iter().position(|t| t.od == id) else {
                bail!(say!(
                    "úkol už v seznamu není",
                    "the task is no longer on the list"
                ));
            };
            let task = &mut list[at];
            let mut said = Said::default();
            for part in change.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                let words = normalize(part).join(" ");
                match words.as_str() {
                    word if REMOVES.contains(&word) => {
                        let title = list.remove(at).title();
                        return Ok(say!(
                            "Úkol „{title}“ je smazaný.",
                            "Task “{title}” is deleted."
                        ));
                    }
                    "bez terminu" => {
                        task.termin = None;
                        task.opakovani = None;
                    }
                    "bez projektu" => task.projekt = None,
                    "neopakovat" | "bez opakovani" => task.opakovani = None,
                    _ if words.starts_with("prejmenuj na ") => {
                        let raw: Vec<&str> = part.split_whitespace().skip(2).collect();
                        task.text = raw.join(" ");
                    }
                    _ if let Some(days) = words
                        .strip_prefix("termin o ")
                        .and_then(|rest| rest.split(' ').next()?.parse::<i64>().ok())
                        .filter(|days| days.abs() <= 36_600) =>
                    {
                        let from = task.termin.unwrap_or(today(now));
                        let earlier = words.ends_with(" driv");
                        task.termin = Some(if earlier { from - days } else { from + days });
                    }
                    _ if said.property(part, now) => {}
                    _ => bail!(say!(
                        "nevím, co u úkolu změnit na „{part}“",
                        "I don't know what to change on the task with “{part}”"
                    )),
                }
            }
            if let Some(p) = said.priority {
                task.priorita = p;
            }
            if let Some(c) = said.category {
                task.kategorie = c;
                task.potvrzena = true;
            }
            if let Some(every) = said.every {
                task.opakovani = Some(every);
                // „Každý měsíc“ den neříká, zůstane ten, který úkol má.
                let day = task.termin.filter(|_| !said.dated).or(said.due);
                task.termin = day;
                task.poprve = day;
            } else if let Some(day) = said.due {
                // Odložení opakovaného úkolu platí jednou, další termíny zůstanou.
                task.termin = Some(day);
            }
            if said.project.is_some() {
                task.projekt = said.project;
            }
            let mut answer = say!("Upraveno: {}", "Updated: {}", task.spoken(today(now)));
            if let Some(every) = task.opakovani {
                answer += &format!(", {}", every.name());
            }
            if let Some(project) = &task.projekt {
                answer += &say!(", projekt {project}", ", project {project}");
            }
            Ok(format!("{answer}, {}.", task.kategorie.name()))
        })
    }

    /// Připojí soubor. Uloží se jen cesta, soubor zůstane, kde je.
    pub fn attach(&self, query: &str, path: &str) -> Result<String> {
        match self.find(query) {
            Ok(id) => self.attach_id(id, path),
            Err(answer) => Ok(answer),
        }
    }

    pub fn attach_id(&self, id: i64, path: &str) -> Result<String> {
        ensure!(
            crate::places::is_safe_file(path),
            say!(
                "připojit jde jen dokument nebo obrázek",
                "only a document or a picture can be attached"
            )
        );
        self.list.change(|list| {
            let Some(task) = list.iter_mut().find(|t| t.od == id) else {
                bail!(say!(
                    "úkol už v seznamu není",
                    "the task is no longer on the list"
                ));
            };
            let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
            if task.prilohy.iter().any(|p| p == path) {
                return Ok(say!(
                    "{name} už u úkolu je.",
                    "{name} is already on the task."
                ));
            }
            ensure!(
                task.prilohy.len() < MAX_FILES,
                say!(
                    "u úkolu už je příloh dost",
                    "the task has enough attachments already"
                )
            );
            task.prilohy.push(path.to_string());
            let title = task.title();
            Ok(say!(
                "{name} je u úkolu {title}.",
                "{name} is attached to the task {title}."
            ))
        })
    }

    pub fn detach(&self, id: i64, path: &str) -> Result<()> {
        self.list.change(|list| {
            if let Some(task) = list.iter_mut().find(|t| t.od == id) {
                task.prilohy.retain(|p| p != path);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    /// Středa 23. prosince 2026
    fn now() -> Now {
        Now::parse("2026-12-23 10:00").unwrap()
    }

    #[test]
    fn tasks_are_added_once_and_ticked_off() {
        let db = Db::in_memory(Store::in_memory());
        let tasks = Tasks::open(db.clone()).unwrap();
        assert!(
            tasks
                .add("Zavolat účetní.")
                .unwrap()
                .contains("Zavolat účetní")
        );
        assert!(tasks.add("zavolat účetní").unwrap().contains("už máte"));
        tasks.add("Zavolat do servisu").unwrap();
        assert!(tasks.done("zavolat").unwrap().contains("víc"));
        assert!(tasks.done("účetní").unwrap().contains("Zbývá 1"));
        assert!(tasks.done("auto").unwrap().contains("nemám"));
        // Přežije restart.
        assert!(Tasks::open(db).unwrap().spoken().contains("servisu"));
    }

    /// Úkoly uložené starší verzí se načtou.
    #[test]
    fn older_tasks_are_still_read() {
        let old: Task = serde_json::from_str(r#"{"text":"koupit mléko","od":5}"#).unwrap();
        assert_eq!(old.priorita, Priority::Bezna);
        assert_eq!(old.title(), "koupit mléko");
    }

    #[test]
    fn urgent_tasks_come_first_and_filters_choose() {
        let tasks = Tasks::open(Db::in_memory(Store::in_memory())).unwrap();
        for text in [
            "koupit mléko",
            "poslat klientovi nabídku do pátku, důležité",
            "zaplatit nájem do dneška",
            "projít smlouvu, projekt Luna",
        ] {
            tasks.add_at(text, now()).unwrap();
        }
        assert_eq!(
            tasks.spoken_only(&Filter::default(), now()),
            "Úkoly: zaplatit nájem, dnes; poslat klientovi nabídku, důležité, v pátek; \
             koupit mléko; projít smlouvu."
        );
        let only = |text| tasks.spoken_only(&Filter::read(text).unwrap(), now());
        assert_eq!(
            only("jaké mám úkoly na dnes"),
            "Úkoly: zaplatit nájem, dnes."
        );
        assert_eq!(only("úkoly k projektu luna"), "Úkoly: projít smlouvu.");
        assert_eq!(only("úkoly na nákup"), "Úkoly: koupit mléko.");
        assert_eq!(only("úkoly po termínu"), "Žádný takový úkol nemáte.");
        assert!(tasks.brief(now()).ends_with("Dalších úkolů: 2."));
    }

    #[test]
    fn repeating_task_moves_on_and_can_be_taken_back() {
        let tasks = Tasks::open(Db::in_memory(Store::in_memory())).unwrap();
        tasks
            .add_at("poslat fakturu za minulý měsíc každého prvního", now())
            .unwrap();
        let before = tasks.all();
        assert_eq!(before[0].title(), "poslat fakturu za prosinec");
        let answer = tasks.finish(before[0].od, now()).unwrap();
        assert_eq!(
            answer,
            "Hotovo: poslat fakturu za prosinec. Příště 1. února."
        );
        assert_eq!(tasks.all()[0].title(), "poslat fakturu za leden");
        assert_eq!(tasks.done_list().len(), 1);
        let change = Change::between(&before, &tasks.all()).unwrap();
        tasks.put_back(&change).unwrap();
        assert_eq!(tasks.all(), before);
        assert!(tasks.done_list().is_empty());
    }

    #[test]
    fn tasks_are_changed_by_words() {
        let tasks = Tasks::open(Db::in_memory(Store::in_memory())).unwrap();
        tasks.add_at("připravit scénář", now()).unwrap();
        let id = tasks.all()[0].od;
        let edit = |change| tasks.edit_id(id, change, now());
        assert_eq!(
            edit("vysoká priorita, do pátku, kategorie práce").unwrap(),
            "Upraveno: připravit scénář, důležité, v pátek, práce."
        );
        // Podle toho se zařadí i další.
        tasks.add_at("dopsat scénář", now()).unwrap();
        assert_eq!(tasks.all()[1].kategorie, Category::Prace);
        assert!(edit("na fialovo").is_err());
        assert_eq!(
            edit("bez termínu").unwrap(),
            "Upraveno: připravit scénář, důležité, práce."
        );
        assert!(
            tasks
                .attach_id(id, r"C:\a\plan.pdf")
                .unwrap()
                .contains("plan.pdf")
        );
        assert!(tasks.attach_id(id, r"C:\a\virus.exe").is_err());
        assert_eq!(tasks.all()[0].prilohy.len(), 1);
        assert!(edit("smazat").unwrap().contains("smazaný"));
        assert_eq!(tasks.count(), 1);
    }

    #[test]
    fn repeating_task_keeps_its_day() {
        let (tools, _) = crate::tools::tests::fake_tools("ukoly-opakovani");
        let tasks = &tools.tasks;
        let now = Now::local();
        let day = today(now);
        tasks.add("zaplatit nájem za 10 dní").unwrap();
        let task = || tasks.filtered(&Filter::default(), now)[0].clone();
        assert_eq!(task().termin, Some(day + 10));
        // „Každý měsíc“ den nemění.
        tasks.edit_id(task().od, "každý měsíc", now).unwrap();
        assert_eq!(
            (task().termin, task().poprve),
            (Some(day + 10), Some(day + 10))
        );
        // Odložení platí jednou, další termín je zase z původní řady.
        tasks.edit_id(task().od, "zítra", now).unwrap();
        assert_eq!(
            (task().termin, task().poprve),
            (Some(day + 1), Some(day + 10))
        );
        tasks.finish(task().od, now).unwrap();
        assert_eq!(task().termin, Some(day + 10));
    }

    #[test]
    fn listed_things_stay_in_the_text() {
        let now = Now::local();
        for text in ["koupit víno, červené", "vzít notebook, projektor a kabely"] {
            let said = reading::read(text, now);
            assert_eq!(said.text, text);
            assert_eq!((said.priority, said.project), (None, None), "{text}");
        }
        assert!(
            reading::read("uklidit, barva červená", now)
                .priority
                .is_some()
        );
    }

    #[test]
    fn amount_after_o_is_not_an_hour() {
        for (text, amount) in [
            ("zítra zdražit o 10%", "o 10"),
            ("každý pátek zvednout limit o 5", "o 5"),
            ("zítra prodloužit parkování o 2 hodiny", "o 2 hodiny"),
        ] {
            let said = read(text, now());
            assert_eq!(said.hour, None, "{text}: {}", said.text);
            assert!(said.text.contains(amount), "{text}: {}", said.text);
        }
    }

    #[test]
    fn kind_and_repeat_are_said() {
        let tasks = Tasks::open(Db::in_memory(Store::in_memory())).unwrap();
        let add = |text| tasks.add_at(text, now()).unwrap();
        for (text, said) in [
            (
                "vynést koš každé pondělí",
                "Opakovaný úkol: vynést koš, každé pondělí.",
            ),
            (
                "zametat každou středu",
                "Opakovaný úkol: zametat, každou středu.",
            ),
            ("číst každý den", "Opakovaný úkol: číst, každý den."),
            (
                "splátka každého patnáctého",
                "Opakovaný úkol: splátka, 15. ledna, každý měsíc.",
            ),
        ] {
            assert!(add(text).starts_with(said), "{text}");
        }
        assert!(add("volat Petrovi").starts_with("Přidávám úkol: volat Petrovi."));

        let day = |text: &str| Some(today(Now::parse(&format!("{text} 00:00")).unwrap()));
        let (monday, tomorrow) = (day("2026-12-28"), day("2026-12-24"));
        for (text, name, due, hour) in [
            (
                "vynést koš každé pondělí v osm",
                "vynést koš",
                monday,
                (8, 0),
            ),
            (
                "každé pondělí v osm vynést koš",
                "vynést koš",
                monday,
                (8, 0),
            ),
            (
                "vynést koš, každé pondělí v osm",
                "vynést koš",
                monday,
                (8, 0),
            ),
            (
                "vynést koš v osm každé pondělí",
                "vynést koš",
                monday,
                (8, 0),
            ),
            (
                "koupit chleba na zítra v osm",
                "koupit chleba",
                tomorrow,
                (8, 0),
            ),
            ("jít k zubaři zítra v osm", "jít k zubaři", tomorrow, (8, 0)),
            (
                "zítra jít k zubaři v půl třetí",
                "jít k zubaři",
                tomorrow,
                (14, 30),
            ),
            (
                "jít k zubaři zítra ve dvě ráno",
                "jít k zubaři",
                tomorrow,
                (2, 0),
            ),
        ] {
            let said = read(text, now());
            assert_eq!(said.text, name, "{text}");
            assert_eq!((said.due, said.hour), (due, Some(hour)), "{text}");
        }
        for text in ["zavolat v osm", "opravit byt v 5. patře"] {
            let said = read(text, now());
            assert_eq!(
                (said.text.as_str(), said.hour, said.due),
                (text, None, None)
            );
        }
        assert_eq!(read("uvařit večer polévku zítra", now()).hour, None);
    }

    #[test]
    fn tasks_of_one_day_are_listed() {
        let (tools, _) = crate::tools::tests::fake_tools("ukoly-dne");
        let now = Now::local();
        let add = |text: &str| tools.tasks.add_at(text, now).unwrap();
        add("zalít kytky každý den");
        add("umýt auto zítra");
        add("poslat balík dnes");
        let titles = |text: &str| {
            let filter = Filter::read(text).unwrap();
            let list = tools.tasks.filtered(&filter, now).into_iter();
            list.map(|t| t.title()).collect::<Vec<_>>()
        };
        for text in ["jaké mám úkoly na zítra", "vypiš mi zítřejší úkoly"] {
            let found = titles(text);
            assert!(found.contains(&"umýt auto".into()), "{text}: {found:?}");
            // Denní úkol do dne patří.
            assert!(found.contains(&"zalít kytky".into()), "{text}: {found:?}");
            assert_eq!(found.len(), 2, "{text}: {found:?}");
        }
        assert!(titles("úkoly na dnes").contains(&"poslat balík".into()));
        // Dnešek řečený jako den v týdnu je dnešek.
        let day = usize::from(now.weekday);
        let named = [
            "neděli",
            "pondělí",
            "úterý",
            "středu",
            "čtvrtek",
            "pátek",
            "sobotu",
        ][day];
        let adjective = [
            "nedělní",
            "pondělní",
            "úterní",
            "středeční",
            "čtvrteční",
            "páteční",
            "sobotní",
        ][day];
        for text in [
            format!("jaké mám úkoly na {named}"),
            format!("vypiš mi {adjective} úkoly"),
        ] {
            let today_only = Filter {
                due: Some(Due::Today),
                ..Default::default()
            };
            assert_eq!(Filter::read(&text), Some(today_only), "{text}");
        }
        // „Do pátku“ jsou i dřívější, to výběr podle dne neumí.
        assert_eq!(Filter::read("úkoly do pátku"), None);
    }
}
