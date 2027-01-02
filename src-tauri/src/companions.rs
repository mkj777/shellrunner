//! The names and figures of the user's own chats.

use serde::{Deserialize, Serialize};

const SHAPES: [&str; 6] = ["dome", "cuboid", "clover", "capsule", "droplet", "ears"];
const COLORS: [&str; 6] = [
    "#e8c26a", "#7cb7ff", "#f29379", "#b89aff", "#66d9b3", "#e88db4",
];
const NAMES: [&str; 14] = [
    "Finn", "Nora", "Taro", "Sora", "Ren", "Luma", "Moss", "Ada", "Vex", "Juno", "Kip", "Nori",
    "Sol", "Kora",
];
const NAME_MOST: usize = 18;
const ROLE_MOST: usize = 36;
const SCOPE_MOST: usize = 300;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Companion {
    pub id: String,
    pub name: String,
    pub role: String,
    pub scope: String,
    pub shape: String,
    pub color: String,
    /// The folder of its project; none for a chat that belongs to no project.
    pub project: Option<String>,
    /// The one main companion.
    pub main: bool,
    /// The terminal its session runs in, while there is one.
    pub tab: Option<String>,
    pub used: f64,
}

/// What the user or the companion itself changes; what is missing stays.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Change {
    pub name: Option<String>,
    pub role: Option<String>,
    pub scope: Option<String>,
    pub shape: Option<String>,
    pub color: Option<String>,
}

/// What an agent is told about itself.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Identity {
    pub name: String,
    pub role: String,
    pub scope: String,
    pub main: bool,
}

/// What the agents' side reads from the bus.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Identities {
    /// Whether the chat view is on, so that agents have a name at all.
    pub on: bool,
    pub by_tab: std::collections::BTreeMap<String, Identity>,
}

const PLAN: &str = "Before you build something, ask the user once how: quick without a pull \
request, quick with one pull request, or normal with issues and pull requests. Offer these as choices \
if you have a tool for that, and name the one you recommend. Hand work out with start_task instead of \
subagents of your own: its agent reports into the user's list and does not wake you.";

const DELEGATE: &str = "You do no work in this conversation yourself. Hand every piece of work, \
also a small one, to an agent of its own with start_task and say in one sentence what you handed out. \
For work that belongs to no project, leave project out. Its report goes into the user's list and does \
not wake you. Only answer, plan and look up with tasks what is running.";

const MAIN_ROLE: &str = "Personal coordinator";
const MAIN_SCOPE: &str =
    "General and cross-project planning, hands every piece of work to a task agent of its own";

impl Identity {
    /// The few sentences with which an agent learns who it is.
    pub fn say(&self) -> String {
        let Identity {
            name, role, scope, ..
        } = self;
        let (what, rename) = match self.main {
            true => (
                DELEGATE,
                "The user renames you only in shellrunner's Settings.",
            ),
            false => (
                PLAN,
                "If the user gives you another name, call rename_self with it.",
            ),
        };
        format!(
            "[shellrunner] Your name is {name}. Role: {role}. Area: {scope}. This is who you are to \
             the user; it takes away none of your abilities, tools or rights. {rename} {what}"
        )
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Companions {
    pub list: Vec<Companion>,
}

/// One line without control characters, at most `most` characters long.
fn line(text: &str, most: usize) -> String {
    let plain: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    words
        .join(" ")
        .chars()
        .take(most)
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn same_folder(a: &str, b: &str) -> bool {
    match cfg!(windows) {
        true => a
            .replace('/', "\\")
            .eq_ignore_ascii_case(&b.replace('/', "\\")),
        false => a == b,
    }
}

impl Companions {
    pub fn of_tab(&self, tab: &str) -> Option<&Companion> {
        self.list.iter().find(|c| c.tab.as_deref() == Some(tab))
    }

    pub fn main(&self) -> Option<&Companion> {
        self.list.iter().find(|c| c.main)
    }

    /// The first of `all` that the fewest companions have.
    fn rarest(&self, all: &[&'static str], of: impl Fn(&Companion) -> &str) -> &'static str {
        let worn = |x: &str| self.list.iter().filter(|c| of(c) == x).count();
        all.iter().min_by_key(|x| worn(x)).copied().unwrap_or("")
    }

    fn free_name(&self) -> String {
        let taken = |name: &str| self.list.iter().any(|c| c.name.eq_ignore_ascii_case(name));
        (1..)
            .flat_map(|round| {
                NAMES.iter().map(move |name| match round {
                    1 => name.to_string(),
                    n => format!("{name} {n}"),
                })
            })
            .find(|name| !taken(name))
            .unwrap_or_default()
    }

    /// Makes the main companion the user chose, once.
    pub fn choose_main(&mut self, chosen: &Change, now: f64) -> Result<Companion, String> {
        if self.main().is_some() {
            return Err("There is a main companion already".into());
        }
        self.list.push(Companion {
            id: "main".into(),
            role: MAIN_ROLE.into(),
            scope: MAIN_SCOPE.into(),
            shape: SHAPES[0].into(),
            color: COLORS[0].into(),
            main: true,
            used: now,
            ..Companion::default()
        });
        let made = match chosen.name {
            Some(_) => self.change("main", chosen),
            None => Err("A name is needed".into()),
        };
        if made.is_err() {
            self.list.pop();
        }
        made
    }

    /// Gives a companion the session it goes on in.
    pub fn sit(&mut self, id: &str, tab: &str, now: f64) {
        if let Some(c) = self.list.iter_mut().find(|c| c.id == id) {
            c.tab = Some(tab.into());
            c.used = now;
        }
    }

    /// Gives a session its companion: the one of the project that has no session now, or a new one.
    /// Says whether anything changed.
    pub fn meet(&mut self, tab: &str, project: Option<(&str, &str)>, now: f64) -> bool {
        if self.of_tab(tab).is_some() {
            return false;
        }
        let waiting = project.and_then(|(folder, _)| {
            self.list.iter_mut().find(|c| {
                !c.main
                    && c.tab.is_none()
                    && c.project.as_deref().is_some_and(|p| same_folder(p, folder))
            })
        });
        if let Some(known) = waiting {
            known.tab = Some(tab.into());
            known.used = now;
            return true;
        }
        let new = Companion {
            id: format!("c-{tab}"),
            name: self.free_name(),
            role: match project {
                Some((_, name)) => line(&format!("Works on {name}"), ROLE_MOST),
                None => "General help".into(),
            },
            scope: match project {
                Some((_, name)) => line(&format!("The project {name}"), SCOPE_MOST),
                None => "Questions and work outside a project".into(),
            },
            shape: self.rarest(&SHAPES, |c| &c.shape).into(),
            color: self.rarest(&COLORS, |c| &c.color).into(),
            project: project.map(|(folder, _)| folder.into()),
            main: false,
            tab: Some(tab.into()),
            used: now,
        };
        self.list.push(new);
        true
    }

    /// Parts companions from terminals that are gone. One of a project waits for its next session
    /// unless another of the project is there; one without a project goes with its terminal.
    pub fn part(&mut self, there: impl Fn(&str) -> bool) -> bool {
        let gone = |c: &Companion| c.tab.as_deref().is_some_and(|t| !there(t));
        if !self.list.iter().any(gone) {
            return false;
        }
        for c in self.list.iter_mut() {
            if c.tab.as_deref().is_some_and(|t| !there(t)) {
                c.tab = None;
            }
        }
        let all = self.list.clone();
        let stays = |c: &Companion| {
            let Some(mine) = c.project.as_deref() else {
                return c.main || c.tab.is_some();
            };
            c.main
                || c.tab.is_some()
                || !all.iter().any(|o| {
                    let ahead = o.tab.is_some() || (o.used, &o.id) > (c.used, &c.id);
                    o.id != c.id
                        && !o.main
                        && ahead
                        && o.project.as_deref().is_some_and(|p| same_folder(p, mine))
                })
        };
        self.list.retain(stays);
        true
    }

    /// Changes one companion. A name that another one has is refused.
    pub fn change(&mut self, id: &str, change: &Change) -> Result<Companion, String> {
        let name = match &change.name {
            Some(name) => {
                let name = line(name, NAME_MOST);
                if name.is_empty() {
                    return Err("A name is needed".into());
                }
                let taken =
                    |c: &Companion| c.id != id && c.name.to_lowercase() == name.to_lowercase();
                if self.list.iter().any(taken) {
                    return Err(format!("Another companion is already called {name}"));
                }
                Some(name)
            }
            None => None,
        };
        let known = |all: &[&str], x: &Option<String>, what: &str| match x {
            Some(x) if !all.contains(&x.as_str()) => Err(format!("There is no such {what}")),
            _ => Ok(()),
        };
        known(&SHAPES, &change.shape, "shape")?;
        known(&COLORS, &change.color, "color")?;
        let c = self
            .list
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or("There is no such companion")?;
        let role = change.role.as_deref().map(|r| line(r, ROLE_MOST));
        let scope = change.scope.as_deref().map(|s| line(s, SCOPE_MOST));
        c.name = name.unwrap_or_else(|| c.name.clone());
        c.role = role
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| c.role.clone());
        c.scope = scope
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| c.scope.clone());
        c.shape = change.shape.clone().unwrap_or_else(|| c.shape.clone());
        c.color = change.color.clone().unwrap_or_else(|| c.color.clone());
        Ok(c.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: Option<(&str, &str)> = Some(("C:\\code\\app", "app"));

    fn met(tabs: &[(&str, Option<(&str, &str)>)]) -> Companions {
        let mut all = Companions::default();
        for (i, (tab, project)) in tabs.iter().enumerate() {
            assert!(all.meet(tab, *project, i as f64));
        }
        all
    }

    #[test]
    fn each_session_gets_a_companion_of_its_own_once() {
        let mut all = met(&[("a", APP), ("b", None)]);
        assert!(!all.meet("a", APP, 9.0));
        let (a, b) = (all.of_tab("a").unwrap(), all.of_tab("b").unwrap());
        assert!(a.name != b.name && a.shape != b.shape && a.color != b.color);
        assert_eq!(
            (a.role.as_str(), b.project.as_deref()),
            ("Works on app", None)
        );
    }

    #[test]
    fn a_project_keeps_its_companion_and_a_loose_chat_does_not() {
        let mut all = met(&[("a", APP), ("b", None)]);
        let name = all.of_tab("a").unwrap().name.clone();
        assert!(all.part(|_| false));
        assert_eq!(all.list.len(), 1);
        assert!(!all.part(|_| false));
        assert!(all.meet("c", Some(("C:\\code\\app", "app")), 5.0));
        assert_eq!(all.of_tab("c").unwrap().name, name);
    }

    #[test]
    fn of_two_chats_in_a_project_one_waits_for_the_next_session() {
        let mut one_left = met(&[("a", APP), ("b", APP)]);
        one_left.part(|t| t == "b");
        assert_eq!(one_left.list.len(), 1);
        assert!(one_left.of_tab("b").is_some());
        let mut none_left = met(&[("a", APP), ("b", APP)]);
        let latest = none_left.of_tab("b").unwrap().id.clone();
        none_left.part(|_| false);
        assert_eq!(none_left.list.len(), 1);
        assert_eq!(none_left.list[0].id, latest);
    }

    #[test]
    fn an_agent_is_told_who_it_is_and_only_the_main_one_hands_everything_out() {
        let me = Identity {
            name: "Finn".into(),
            role: "Desktop".into(),
            scope: "The project app".into(),
            main: false,
        };
        let said = me.say();
        assert!(said.contains("Your name is Finn. Role: Desktop. Area: The project app."));
        assert!(said.contains("rename_self") && !said.contains(DELEGATE));
        let main = Identity { main: true, ..me }.say();
        assert!(!main.contains("rename_self") && main.contains(DELEGATE));
    }

    #[test]
    fn the_main_companion_is_chosen_once_and_keeps_its_place_without_a_session() {
        let mut all = met(&[("a", APP)]);
        let named = |name: &str, color: &str| Change {
            name: Some(name.into()),
            shape: Some("ears".into()),
            color: Some(color.into()),
            ..Default::default()
        };
        let taken = all.list[0].name.clone();
        assert!(all.choose_main(&Change::default(), 1.0).is_err());
        assert!(all.choose_main(&named(&taken, COLORS[1]), 1.0).is_err());
        assert!(all.choose_main(&named("Kora", "red"), 1.0).is_err());
        assert!(all.main().is_none());
        let main = all.choose_main(&named("Kora", COLORS[1]), 1.0).unwrap();
        assert_eq!(
            (main.shape.as_str(), main.role.as_str()),
            ("ears", MAIN_ROLE)
        );
        assert!(all.choose_main(&named("Mika", COLORS[1]), 2.0).is_err());
        all.sit(&main.id, "m", 3.0);
        assert!(all.of_tab("m").unwrap().main);
        assert!(!all.meet("m", None, 4.0), "its session gets no second one");
        all.part(|t| t == "a");
        assert_eq!(all.main().unwrap().tab, None);
    }

    #[test]
    fn names_are_kept_short_plain_and_different() {
        let mut all = met(&[("a", APP), ("b", None)]);
        let (a, b) = (all.list[0].id.clone(), all.list[1].name.clone());
        let named = |name: &str| Change {
            name: Some(name.into()),
            ..Default::default()
        };
        let long = all.change(&a, &named("  Ada\n\u{1b}Lovelace the very first  "));
        assert_eq!(long.unwrap().name, "Ada Lovelace the v");
        assert!(all.change(&a, &named(" \n ")).is_err());
        assert!(all.change(&a, &named(&b.to_uppercase())).is_err());
        let wrong = Change {
            color: Some("red".into()),
            ..Default::default()
        };
        assert!(all.change(&a, &wrong).is_err());
        assert_eq!(all.list[0].name, "Ada Lovelace the v");
    }
}
