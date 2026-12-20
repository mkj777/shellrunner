use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MIN_RATIO: f64 = 0.15;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Term,
    Browser,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    Row,
    Col,
}

/// The agent a terminal runs, kept so it can be resumed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Agent {
    pub kind: String,
    pub session: Option<String>,
    pub config_dir: Option<String>,
    pub cwd: Option<String>,
    pub transcript: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Tab {
    pub kind: Kind,
    pub name: Option<String>,
    pub title: String,
    pub cwd: String,
    pub url: String,
    pub account: String,
    pub agent: Option<Agent>,
    /// When someone or an agent last worked here, in seconds.
    pub used: Option<f64>,
    /// The workspace of the agent that started this one with `start_agent`.
    pub started_by: Option<String>,
    /// Whether an agent started the one here, from layouts that did not note which.
    #[serde(alias = "by_chef")]
    pub started: bool,
    /// The level of the agent here, if another agent or a task started it.
    pub grant: Option<Grant>,
    /// The level of an agent that ended here, for when it comes back.
    pub last_level: Option<u8>,
}

/// The level of an agent that another agent or a task started.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Grant {
    /// 1 read or 2 build.
    pub level: u8,
    /// What the running session was started with.
    pub running: u8,
    /// `owner/repo`, or the folder of a project that is not on GitHub.
    pub project: String,
    pub task: String,
    pub at: f64,
}

impl Tab {
    /// The level of an agent that another agent or a task started; none for a session the user
    /// opened. Any trace of the start counts, and without a noted level it is Build.
    pub fn held_level(&self) -> Option<u8> {
        let noted = self.grant.as_ref().map(|g| g.level).or(self.last_level);
        let started = self.started || self.started_by.is_some();
        noted.or(started.then_some(crate::levels::BUILD))
    }

    /// Notes work at `now`, to the minute; says whether that moved the time.
    pub fn touch(&mut self, now: f64) -> bool {
        let moved = self.used.is_none_or(|used| now - used >= 60.0);
        if moved {
            self.used = Some(now);
        }
        moved
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Node {
    Pane {
        id: String,
        tabs: Vec<String>,
        active: String,
    },
    Split {
        id: String,
        dir: Dir,
        ratio: f64,
        a: Box<Node>,
        b: Box<Node>,
    },
}

impl Node {
    fn leaf(id: String, tab: String) -> Node {
        Node::Pane {
            id,
            tabs: vec![tab.clone()],
            active: tab,
        }
    }

    pub fn panes(&self) -> Vec<(&str, &[String], &str)> {
        match self {
            Node::Pane { id, tabs, active } => vec![(id, tabs, active)],
            Node::Split { a, b, .. } => {
                let mut out = a.panes();
                out.extend(b.panes());
                out
            }
        }
    }

    fn visit(&mut self, f: &mut impl FnMut(&mut Node)) {
        if let Node::Split { a, b, .. } = self {
            a.visit(f);
            b.visit(f);
        }
        f(self);
    }

    /// The tree without one pane; `None` if nothing is left.
    fn without(self, pane: &str) -> Option<Node> {
        match self {
            Node::Pane { ref id, .. } if id == pane => None,
            Node::Split {
                id,
                dir,
                ratio,
                a,
                b,
            } => match (a.without(pane), b.without(pane)) {
                (Some(a), Some(b)) => Some(Node::Split {
                    id,
                    dir,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                }),
                (a, b) => a.or(b),
            },
            leaf => Some(leaf),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub custom_name: Option<String>,
    pub fixed_name: Option<String>,
    pub pinned: bool,
    pub account: String,
    pub root: Node,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Layout {
    pub workspaces: Vec<Workspace>,
    pub detached: Vec<String>,
    pub tabs: BTreeMap<String, Tab>,
    next: u64,
    run: String,
}

/// Title a program set, unless it is just a path or a program name.
pub fn clean_title(raw: &str) -> String {
    let t = raw
        .trim_start_matches(|c: char| {
            ('\u{2800}'..='\u{28ff}').contains(&c) || "✳✻✽✶✢·*•◐◓◑◒".contains(c) || c == ' '
        })
        .trim();
    let drive = t.len() > 2 && t.as_bytes()[1] == b':' && t.as_bytes()[2] == b'\\';
    let program = t.to_ascii_lowercase().ends_with(".exe");
    if drive || program || t.starts_with("Administrator:") || t == "PowerShell" {
        return String::new();
    }
    strip_branch(t).to_string()
}

/// Claude Code appends " (Branch N)" to the title of a copied session.
fn strip_branch(title: &str) -> &str {
    let Some(open) = title.rfind(" (Branch") else {
        return title;
    };
    let tail = &title[open + " (Branch".len()..];
    let number = tail.strip_prefix(' ').unwrap_or("");
    let number = number.strip_suffix(')').unwrap_or("x");
    if tail == ")" || (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())) {
        title[..open].trim_end()
    } else {
        title
    }
}

/// Last part of a folder, `~` for the home folder.
pub fn folder_name(path: &str, home: &str) -> String {
    let norm = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_string();
    let p = norm(path);
    if p.eq_ignore_ascii_case(&norm(home)) {
        return "~".into();
    }
    p.rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("/")
        .to_string()
}

impl Layout {
    /// An id that no earlier run handed out.
    pub fn new_id(&mut self, prefix: &str) -> String {
        if self.run.is_empty() {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            self.run = format!("{secs:x}");
        }
        self.next += 1;
        format!("{prefix}-{}-{}", self.run, self.next)
    }

    pub fn label(&self, tab: &str, home: &str) -> String {
        let Some(t) = self.tabs.get(tab) else {
            return String::new();
        };
        if let Some(name) = &t.name {
            return name.clone();
        }
        if !t.title.is_empty() {
            return t.title.clone();
        }
        if t.kind == Kind::Browser {
            let rest = t.url.split("://").nth(1).unwrap_or("");
            let host = rest.split('/').next().unwrap_or("");
            return if host.is_empty() {
                "New tab".into()
            } else {
                host.into()
            };
        }
        folder_name(&t.cwd, home)
    }

    fn auto_name(&self, ws: &Workspace, home: &str) -> String {
        let panes = ws.root.panes();
        let Some((_, tabs, _)) = panes.first() else {
            return String::new();
        };
        let claude = tabs.iter().find(|t| {
            self.tabs
                .get(*t)
                .is_some_and(|t| t.agent.is_some() && !t.title.is_empty())
        });
        match (self.tabs.get(&tabs[0]), claude) {
            (Some(first), Some(claude)) if first.name.is_none() => self.tabs[claude].title.clone(),
            _ => self.label(&tabs[0], home),
        }
    }

    pub fn workspace_name(&self, ws: &Workspace, home: &str) -> String {
        ws.custom_name
            .clone()
            .or_else(|| ws.fixed_name.clone())
            .unwrap_or_else(|| self.auto_name(ws, home))
    }

    pub fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    pub fn workspace_mut(&mut self, id: &str) -> Result<&mut Workspace, String> {
        self.workspaces
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or_else(|| "There is no such workspace".into())
    }

    /// Workspace id and pane id that hold a tab.
    pub fn place_of(&self, tab: &str) -> Option<(String, String)> {
        self.workspaces.iter().find_map(|w| {
            w.root
                .panes()
                .into_iter()
                .find(|(_, tabs, _)| tabs.iter().any(|t| t == tab))
                .map(|(pane, ..)| (w.id.clone(), pane.to_string()))
        })
    }

    fn workspace_of_pane(&self, pane: &str) -> Option<String> {
        self.workspaces
            .iter()
            .find(|w| w.root.panes().iter().any(|(p, ..)| *p == pane))
            .map(|w| w.id.clone())
    }

    fn insert(&mut self, tab: Tab) -> String {
        let id = self.new_id("p");
        self.tabs.insert(id.clone(), tab);
        id
    }

    pub fn create_workspace(&mut self, tab: Tab, account: &str) -> (String, String) {
        let tab = self.insert(tab);
        let id = self.new_id("w");
        let pane = self.new_id("n");
        self.workspaces.push(Workspace {
            id: id.clone(),
            custom_name: None,
            fixed_name: None,
            pinned: false,
            account: account.into(),
            root: Node::leaf(pane, tab.clone()),
        });
        (id, tab)
    }

    fn fix_name(&mut self, ws: &str, home: &str) {
        let Some(w) = self.workspace(ws) else { return };
        if w.fixed_name.is_some() {
            return;
        }
        let name = self.auto_name(w, home);
        if let Ok(w) = self.workspace_mut(ws) {
            w.fixed_name = Some(name);
        }
    }

    fn push_into(&mut self, ws: &str, pane: &str, tab: &str) -> Result<(), String> {
        let mut found = false;
        self.workspace_mut(ws)?.root.visit(&mut |n| {
            if let Node::Pane { id, tabs, active } = n {
                if id == pane {
                    tabs.push(tab.into());
                    *active = tab.into();
                    found = true;
                }
            }
        });
        found
            .then_some(())
            .ok_or_else(|| "There is no such pane".into())
    }

    /// Adds a tab to a pane, or to the first pane of the workspace.
    pub fn add_tab(
        &mut self,
        ws: &str,
        pane: Option<&str>,
        tab: Tab,
        home: &str,
    ) -> Result<String, String> {
        let root = &self.workspace(ws).ok_or("There is no such workspace")?.root;
        let pane = match pane {
            Some(p) => p.to_string(),
            None => root.panes()[0].0.to_string(),
        };
        self.fix_name(ws, home);
        let id = self.insert(tab);
        self.push_into(ws, &pane, &id).inspect_err(|_| {
            self.tabs.remove(&id);
        })?;
        Ok(id)
    }

    /// Splits the pane of `at` and puts a new tab into the new half.
    pub fn split(&mut self, at: &str, dir: Dir, tab: Tab) -> Result<String, String> {
        let (ws, pane) = self.place_of(at).ok_or("There is no such tab")?;
        let id = self.insert(tab);
        let split = self.new_id("n");
        let fresh = self.new_id("n");
        let mut leaf = Some(Node::leaf(fresh, id.clone()));
        self.workspace_mut(&ws)?.root.visit(&mut |n| {
            if matches!(n, Node::Pane { id, .. } if *id == pane) {
                if let Some(b) = leaf.take() {
                    let a = n.clone();
                    *n = Node::Split {
                        id: split.clone(),
                        dir,
                        ratio: 0.5,
                        a: Box::new(a),
                        b: Box::new(b),
                    };
                }
            }
        });
        Ok(id)
    }

    /// Takes a tab out of its pane; empty panes and workspaces go with it.
    fn unplace(&mut self, tab: &str, home: &str) {
        self.detached.retain(|t| t != tab);
        let Some((ws, pane)) = self.place_of(tab) else {
            return;
        };
        let first = self
            .workspace(&ws)
            .and_then(|w| w.root.panes().first().map(|p| p.1[0] == tab))
            .unwrap_or(false);
        if first {
            self.fix_name(&ws, home);
        }
        let mut emptied = false;
        if let Ok(w) = self.workspace_mut(&ws) {
            w.root.visit(&mut |n| {
                if let Node::Pane { id, tabs, active } = n {
                    if *id != pane {
                        return;
                    }
                    let Some(i) = tabs.iter().position(|t| t == tab) else {
                        return;
                    };
                    tabs.remove(i);
                    match tabs.get(i.min(tabs.len().saturating_sub(1))) {
                        Some(next) if active == tab => *active = next.clone(),
                        Some(_) => {}
                        None => emptied = true,
                    }
                }
            });
        }
        if !emptied {
            return;
        }
        let Some(i) = self.workspaces.iter().position(|w| w.id == ws) else {
            return;
        };
        match self.workspaces[i].root.clone().without(&pane) {
            Some(root) => self.workspaces[i].root = root,
            None => {
                self.workspaces.remove(i);
            }
        }
    }

    pub fn remove_tab(&mut self, tab: &str, home: &str) -> Option<Tab> {
        self.unplace(tab, home);
        self.tabs.remove(tab)
    }

    pub fn detach(&mut self, tab: &str, home: &str) -> Result<(), String> {
        if !self.tabs.contains_key(tab) {
            return Err("There is no such tab".into());
        }
        self.unplace(tab, home);
        self.detached.push(tab.into());
        Ok(())
    }

    /// Moves a tab, detached or not, into a pane.
    pub fn show(&mut self, tab: &str, pane: &str, home: &str) -> Result<(), String> {
        if !self.tabs.contains_key(tab) {
            return Err("There is no such tab".into());
        }
        let ws = self
            .workspace_of_pane(pane)
            .ok_or("There is no such pane")?;
        if self.place_of(tab).is_some_and(|(_, p)| p == pane) {
            return self.select(tab);
        }
        self.fix_name(&ws, home);
        self.unplace(tab, home);
        self.push_into(&ws, pane, tab)
    }

    pub fn select(&mut self, tab: &str) -> Result<(), String> {
        let (ws, pane) = self.place_of(tab).ok_or("There is no such tab")?;
        self.workspace_mut(&ws)?.root.visit(&mut |n| {
            if let Node::Pane { id, active, .. } = n {
                if *id == pane {
                    *active = tab.into();
                }
            }
        });
        Ok(())
    }

    pub fn ratio(&mut self, ws: &str, split: &str, ratio: f64) -> Result<(), String> {
        let ratio = ratio.clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        self.workspace_mut(ws)?.root.visit(&mut |n| {
            if let Node::Split { id, ratio: r, .. } = n {
                if id == split {
                    *r = ratio;
                }
            }
        });
        Ok(())
    }

    pub fn pin(&mut self, ws: &str, pinned: bool) -> Result<(), String> {
        self.workspace_mut(ws)?.pinned = pinned;
        self.workspaces.sort_by_key(|w| !w.pinned);
        Ok(())
    }

    /// Moves a workspace to a position, keeping pinned ones on top.
    pub fn move_workspace(&mut self, ws: &str, to: usize) -> Result<(), String> {
        let from = self
            .workspaces
            .iter()
            .position(|w| w.id == ws)
            .ok_or("There is no such workspace")?;
        let w = self.workspaces.remove(from);
        self.workspaces.insert(to.min(self.workspaces.len()), w);
        self.workspaces.sort_by_key(|w| !w.pinned);
        Ok(())
    }

    pub fn tabs_of(&self, ws: &str) -> Vec<String> {
        self.workspace(ws)
            .map(|w| {
                w.root
                    .panes()
                    .iter()
                    .flat_map(|(_, tabs, _)| tabs.iter().cloned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Drops references to tabs that are gone and tabs nothing refers to.
    pub fn repair(&mut self) {
        let known = &self.tabs;
        self.detached.retain(|t| known.contains_key(t));
        let missing: Vec<String> = self
            .workspaces
            .iter()
            .flat_map(|w| self.tabs_of(&w.id))
            .filter(|t| !self.tabs.contains_key(t))
            .collect();
        for t in missing {
            self.unplace(&t, "");
        }
        let lost: Vec<String> = self
            .tabs
            .keys()
            .filter(|t| !self.detached.contains(t) && self.place_of(t).is_none())
            .cloned()
            .collect();
        self.detached.extend(lost);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = r"C:\Users\m";

    fn term(cwd: &str) -> Tab {
        Tab {
            cwd: cwd.into(),
            ..Default::default()
        }
    }

    #[test]
    fn an_agent_that_was_started_has_a_level_and_a_session_of_the_user_has_none() {
        let level = |t: Tab| t.held_level();
        let by = || Some("chat".to_string());
        assert_eq!(level(Tab::default()), None);
        let started = || Tab {
            started_by: by(),
            ..Tab::default()
        };
        assert_eq!(level(started()), Some(2));
        let last_level = Some(1);
        assert_eq!(
            level(Tab {
                last_level,
                ..started()
            }),
            Some(1)
        );
        let grant = Some(Grant {
            level: 1,
            ..Grant::default()
        });
        assert_eq!(
            level(Tab {
                grant,
                last_level: Some(2),
                ..started()
            }),
            Some(1)
        );
        let started = true;
        assert_eq!(
            level(Tab {
                started,
                ..Tab::default()
            }),
            Some(2)
        );
        let former: Tab = serde_json::from_str(r#"{"by_chef": true}"#).unwrap();
        assert_eq!(level(former), Some(2));
    }

    #[test]
    fn work_is_noted_to_the_minute() {
        let mut tab = term(HOME);
        assert!(tab.touch(100.0));
        assert!(!tab.touch(159.0));
        assert!(tab.touch(160.0));
        assert_eq!(tab.used, Some(160.0));
    }

    #[test]
    fn workspaces_move_but_never_past_the_pinned_ones() {
        let mut l = Layout::default();
        let [a, b, c] = [0; 3].map(|_| l.create_workspace(term(HOME), "").0);
        let order = |l: &Layout| {
            l.workspaces
                .iter()
                .map(|w| w.id.clone())
                .collect::<Vec<_>>()
        };
        l.move_workspace(&c, 0).unwrap();
        assert_eq!(order(&l), [c.clone(), a.clone(), b.clone()]);
        l.move_workspace(&c, 9).unwrap();
        assert_eq!(order(&l), [a.clone(), b.clone(), c.clone()]);
        l.pin(&b, true).unwrap();
        l.move_workspace(&c, 0).unwrap();
        assert_eq!(order(&l), [b, c, a]);
        assert!(l.move_workspace("none", 0).is_err());
    }

    #[test]
    fn closing_the_last_tab_closes_pane_and_workspace() {
        let mut l = Layout::default();
        let (ws, a) = l.create_workspace(term(HOME), "");
        let b = l.split(&a, Dir::Row, term(HOME)).unwrap();
        assert_eq!(l.tabs_of(&ws), [a.clone(), b.clone()]);
        l.remove_tab(&a, HOME);
        assert_eq!(l.workspace(&ws).unwrap().root.panes().len(), 1);
        l.remove_tab(&b, HOME);
        assert!(l.workspaces.is_empty() && l.tabs.is_empty());
    }

    #[test]
    fn the_name_follows_the_first_terminal_until_a_second_tab() {
        let mut l = Layout::default();
        let (ws, a) = l.create_workspace(term(HOME), "");
        let name = |l: &Layout| l.workspace_name(l.workspace(&ws).unwrap(), HOME);
        assert_eq!(name(&l), "~");
        l.tabs.get_mut(&a).unwrap().cwd = r"C:\dev\api".into();
        assert_eq!(name(&l), "api");
        l.add_tab(&ws, None, term(HOME), HOME).unwrap();
        l.tabs.get_mut(&a).unwrap().cwd = r"C:\dev\web".into();
        assert_eq!(name(&l), "api");
    }

    #[test]
    fn a_tab_moves_between_workspaces() {
        let mut l = Layout::default();
        let (_, a) = l.create_workspace(term(HOME), "");
        let (other, b) = l.create_workspace(term(HOME), "");
        let pane = l.place_of(&b).unwrap().1;
        l.show(&a, &pane, HOME).unwrap();
        assert_eq!(l.workspaces.len(), 1);
        assert_eq!(l.tabs_of(&other), [b, a]);
    }

    #[test]
    fn titles_that_say_nothing_are_ignored() {
        assert_eq!(clean_title("⠂ Fix the build"), "Fix the build");
        assert_eq!(clean_title(r"C:\Program Files\PowerShell\7\pwsh.exe"), "");
        assert_eq!(clean_title("✳ Claude Code"), "Claude Code");
        assert_eq!(clean_title("✳ CHEF SESSION (Branch 3)"), "CHEF SESSION");
        assert_eq!(clean_title("CHEF SESSION (Branch)"), "CHEF SESSION");
        assert_eq!(clean_title("Fix (Branch names)"), "Fix (Branch names)");
    }

    #[test]
    fn a_broken_file_loses_no_tab() {
        let mut l = Layout::default();
        let (_, a) = l.create_workspace(term(HOME), "");
        l.tabs.insert("p-lost".into(), term(HOME));
        l.detached.push("p-gone".into());
        l.repair();
        assert_eq!(l.detached, ["p-lost"]);
        assert!(l.place_of(&a).is_some());
    }
}
