//! Dlouhodobé projekty: co k nim patří za úkoly, kolik je hotovo a kolik zabraly času.

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    db::Db,
    matcher::normalize,
    reply::count,
    say,
    shelf::{Shelf, new_id},
    tasks::{Filter, Hit, Task, Tasks, pick, read, today},
    tracking::{Range, Tracking, spoken_length},
    undo::Change,
};

const MAX: usize = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// Název, případně i s termínem.
    New(String),
    Status(String),
    List,
    /// Dokončený projekt zůstane v přehledu stranou.
    Finish(String),
    Remove(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub nazev: String,
    pub od: i64,
    #[serde(default)]
    pub termin: Option<i64>,
    #[serde(default)]
    pub hotovo: Option<i64>,
}

/// Jak na tom projekt je.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    pub project: Project,
    pub open: Vec<Task>,
    pub done: usize,
    /// Splněné úkoly za posledních osm týdnů, nejstarší první.
    pub weeks: [usize; 8],
    /// Vteřiny tento týden a celkem.
    pub week: i64,
    pub total: i64,
}

impl Board {
    /// Splněná část, `None` bez úkolů.
    pub fn part(&self) -> Option<f32> {
        let all = self.open.len() + self.done;
        (all > 0).then(|| self.done as f32 / all as f32)
    }

    pub fn deadline(&self, now: Now) -> Option<String> {
        let left = self.project.termin? - today(now);
        Some(match left {
            ..0 => say!("po termínu", "past the deadline"),
            0 => say!("termín je dnes", "due today"),
            1 => say!("zbývá 1 den", "1 day left"),
            2..=4 => say!("zbývají {left} dny", "{left} days left"),
            _ => say!("zbývá {left} dní", "{left} days left"),
        })
    }

    fn spoken(&self, now: Now) -> String {
        let name = &self.project.nazev;
        let mut out = say!("Projekt {name}", "Project {name}");
        out += &match self.part() {
            None => say!(": zatím bez úkolů", ": no tasks yet"),
            Some(part) => {
                let (done, all) = (self.done, self.done + self.open.len());
                let percent = (part * 100.0).round();
                let tasks = count(all, "task", "tasks");
                // jiné údaje: anglický tvar
                say!(
                    ": hotovo {done} z {all} úkolů, {percent} procent",
                    ": {done} of {tasks} done, {percent} percent"
                )
            }
        };
        if let Some(deadline) = self.deadline(now) {
            out += &format!(", {deadline}");
        }
        if self.total > 0 {
            let time = spoken_length(self.total);
            out += &say!(", odpracováno {time}", ", {time} worked");
        }
        if let Some(next) = self.open.first() {
            let next = next.title();
            out += &say!(". Další na řadě: {next}", ". Next up: {next}");
        }
        out + "."
    }
}

pub struct Projects(Shelf<Project>);

impl Projects {
    pub fn open(db: Db) -> Result<Self> {
        Shelf::open(db, "projekty").map(Self)
    }

    pub fn all(&self) -> Vec<Project> {
        self.0.all()
    }

    pub fn put_back(&self, change: &Change<Project>) -> Result<()> {
        self.0.put_back(change)
    }

    /// Projekt, který úkol jmenuje, se založí sám.
    pub fn ensure(&self, name: &str, now: Now) -> Result<()> {
        self.0.change(|list| {
            if list.len() < MAX && !list.iter().any(|p| normalize(&p.nazev) == normalize(name)) {
                list.push(Project {
                    nazev: name.to_string(),
                    od: new_id(now.stamp(), list.iter().map(|p| p.od)),
                    termin: None,
                    hotovo: None,
                });
            }
            Ok(())
        })
    }

    pub fn ask(&self, ask: &Ask, tasks: &Tasks, time: &Tracking, now: Now) -> Result<String> {
        match ask {
            Ask::New(text) => self.add(text, now),
            Ask::Status(name) => Ok(match self.find(name) {
                Ok(at) => self.boards(tasks, time, now)[at].spoken(now),
                Err(answer) => answer,
            }),
            Ask::List => Ok(self.spoken(tasks, time, now)),
            Ask::Finish(name) => match self.find(name) {
                Ok(at) => self.finish(self.all()[at].od, now),
                Err(answer) => Ok(answer),
            },
            Ask::Remove(name) => match self.find(name) {
                Ok(at) => {
                    let gone = self.all().swap_remove(at);
                    self.remove(gone.od)?;
                    let name = gone.nazev;
                    Ok(say!(
                        "Projekt {name} je smazaný.",
                        "Project {name} is deleted."
                    ))
                }
                Err(answer) => Ok(answer),
            },
        }
    }

    pub fn finish(&self, id: i64, now: Now) -> Result<String> {
        self.0.change(|list| {
            let project = list.iter_mut().find(|p| p.od == id);
            Ok(match project {
                Some(p) => {
                    p.hotovo = Some(now.stamp());
                    let name = &p.nazev;
                    say!(
                        "Projekt {name} je dokončený. Dobrá práce.",
                        "Project {name} is finished. Good work."
                    )
                }
                None => say!(
                    "Ten projekt už v seznamu není.",
                    "That project is no longer on the list."
                ),
            })
        })
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        self.0.change(|list| {
            list.retain(|p| p.od != id);
            Ok(())
        })
    }

    fn find(&self, name: &str) -> std::result::Result<usize, String> {
        let names: Vec<String> = self.all().into_iter().map(|p| p.nazev).collect();
        match pick(name, &names) {
            Hit::One(at) => Ok(at),
            Hit::None => Err(say!(
                "Projekt „{name}“ nemám.",
                "I don't have the project “{name}”."
            )),
            Hit::Many(which) => {
                let names: Vec<_> = which.iter().map(|i| names[*i].as_str()).collect();
                let names = names.join("; ");
                Err(say!(
                    "Je jich víc, řekněte který: {names}.",
                    "There are more of them, say which one: {names}."
                ))
            }
        }
    }

    fn add(&self, text: &str, now: Now) -> Result<String> {
        let said = read(text, now);
        ensure!(
            !said.text.is_empty(),
            say!("projekt nemá název", "the project has no name")
        );
        ensure!(
            said.text.chars().count() <= 80,
            say!("název je příliš dlouhý", "the name is too long")
        );
        self.0.change(|list| {
            ensure!(
                list.len() < MAX,
                say!(
                    "projektů je už příliš mnoho",
                    "there are too many projects already"
                )
            );
            let same = list
                .iter()
                .any(|p| normalize(&p.nazev) == normalize(&said.text));
            if same {
                let name = &said.text;
                return Ok(say!(
                    "Projekt „{name}“ už máte.",
                    "You already have the project “{name}”."
                ));
            }
            list.push(Project {
                nazev: said.text.clone(),
                od: new_id(now.stamp(), list.iter().map(|p| p.od)),
                termin: said.due,
                hotovo: None,
            });
            let until = said.due.map_or(String::new(), |d| {
                let date = Now::from_stamp(d * DAY).day_and_month();
                say!(", termín {date}", ", due {date}")
            });
            let name = &said.text;
            Ok(say!(
                "Zakládám projekt {name}{until}.",
                "Starting project {name}{until}."
            ))
        })
    }

    /// Všechny projekty v pořadí, v jakém jsou uložené.
    pub fn boards(&self, tasks: &Tasks, time: &Tracking, now: Now) -> Vec<Board> {
        let done = tasks.done_list();
        self.all()
            .into_iter()
            .map(|project| {
                let filter = Filter {
                    project: Some(project.nazev.clone()),
                    ..Filter::default()
                };
                let mine: Vec<_> = done
                    .iter()
                    .filter(|d| {
                        d.projekt
                            .as_ref()
                            .is_some_and(|p| normalize(p) == normalize(&project.nazev))
                    })
                    .collect();
                let mut weeks = [0; 8];
                for d in &mine {
                    let ago = (now.stamp() - d.kdy).max(0) / (7 * DAY);
                    if let Some(at) = 7usize.checked_sub(ago as usize) {
                        weeks[at] += 1;
                    }
                }
                Board {
                    open: tasks.filtered(&filter, now),
                    done: mine.len(),
                    weeks,
                    week: time.spent_on(&project.nazev, Range::Tyden.start(now), now),
                    total: time.spent_on(&project.nazev, i64::MIN, now),
                    project,
                }
            })
            .collect()
    }

    fn spoken(&self, tasks: &Tasks, time: &Tracking, now: Now) -> String {
        let mut boards = self.boards(tasks, time, now);
        boards.retain(|b| b.project.hotovo.is_none());
        if boards.is_empty() {
            return say!(
                "Žádný rozdělaný projekt nemáte. Řekněte třeba „založ projekt Zahrada“.",
                "You have no project in progress. Say for example “start project Garden”."
            );
        }
        let lines: Vec<String> = boards
            .iter()
            .take(6)
            .map(|b| {
                let mut line = b.project.nazev.clone();
                if let Some(part) = b.part() {
                    let percent = (part * 100.0).round();
                    line += &say!(", hotovo {percent} procent", ", {percent} percent done");
                }
                if let Some(deadline) = b.deadline(now) {
                    line += &format!(", {deadline}");
                }
                line
            })
            .collect();
        let lines = lines.join("; ");
        say!("Projekty: {lines}.", "Projects: {lines}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::Store, tracking};

    #[test]
    fn board_puts_tasks_and_time_together() {
        let db = Db::in_memory(Store::in_memory());
        let (tasks, time, projects) = (
            Tasks::open(db.clone()).unwrap(),
            Tracking::open(db.clone()).unwrap(),
            Projects::open(db).unwrap(),
        );
        let now = Now::local();
        let ask = |ask| projects.ask(&ask, &tasks, &time, now).unwrap();
        assert!(ask(Ask::List).contains("nemáte"));
        assert_eq!(
            ask(Ask::New("Nový web".into())),
            "Zakládám projekt Nový web."
        );
        assert!(ask(Ask::New("nový web".into())).contains("už máte"));
        for text in ["navrhnout úvod", "napsat texty", "vybrat fotky"] {
            tasks.add(&format!("{text}, projekt Nový web")).unwrap();
        }
        tasks.add("koupit mléko").unwrap();
        tasks.done("fotky").unwrap();
        let earlier = Now::from_stamp(now.stamp() - 3600);
        time.ask(&tracking::Ask::Start("nový web".into()), earlier)
            .unwrap();
        time.ask(&tracking::Ask::Stop, now).unwrap();
        assert_eq!(
            ask(Ask::Status("web".into())),
            "Projekt Nový web: hotovo 1 z 3 úkolů, 33 procent, odpracováno 1 hodina. \
             Další na řadě: navrhnout úvod."
        );
        assert_eq!(projects.boards(&tasks, &time, now)[0].weeks[7], 1);
        assert!(ask(Ask::Finish("nový web".into())).contains("dokončený"));
        assert!(ask(Ask::List).contains("nemáte"));
        assert!(ask(Ask::Status("zahrada".into())).contains("nemám"));
    }
}
