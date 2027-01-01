use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

/// The git worktree that was made for an agent.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct OwnTree {
    /// The main checkout of its repository.
    pub repo: String,
    pub path: String,
    /// The branch it started on.
    pub branch: String,
    /// When the agent started, in seconds.
    pub at: f64,
}

/// The pull request of an agent's branch, as GitHub last said.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
    pub draft: bool,
    /// `merged` or `closed` once it is over and its agent is still there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
    /// Where the checks and the review of its newest commit stand, while it is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<Checks>,
    /// The checks that were cancelled and have no other result. Not a state of `checks`: an
    /// earlier version could not read a layout with one it does not know.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cancelled: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Checks {
    Running,
    Passed,
    Failed { failed: Vec<String> },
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
    /// The worktree `start_agent` made for its agent; one made for a task is noted there.
    pub own_tree: Option<OwnTree>,
    pub pull_request: Option<PullRequest>,
    /// What its agent pushed and opened itself, and how far its session is read.
    pub session: crate::worked::Session,
}

impl Tab {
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

/// The starter of what the Claude desktop app opened; `@<computer>/claude-desktop` from another one.
pub const DESKTOP: &str = "claude-desktop";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub custom_name: Option<String>,
    #[serde(default)]
    pub renamed: bool,
    pub fixed_name: Option<String>,
    pub pinned: bool,
    pub account: String,
    pub root: Node,
    /// The terminal of the agent that opened it, or `DESKTOP`.
    pub starter: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Layout {
    pub workspaces: Vec<Workspace>,
    /// Only read, from a layout of before 0.9: `repair` gives these a workspace again.
    #[serde(skip_serializing)]
    detached: Vec<String>,
    pub tabs: BTreeMap<String, Tab>,
    starters_recalled: bool,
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

impl Workspace {
    /// Whether the Claude desktop app opened it, on this or another computer.
    pub fn by_desktop_app(&self) -> bool {
        let starter = self.starter.as_deref().unwrap_or("");
        starter.rsplit('/').next() == Some(DESKTOP)
    }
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
            renamed: false,
            fixed_name: None,
            pinned: false,
            account: account.into(),
            root: Node::leaf(pane, tab.clone()),
            starter: None,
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

    /// Whether an agent or the desktop app opened it, also once its session is gone: then only its
    /// terminals still say so, all of them, as the user may show one of an agent in a workspace of their own.
    pub fn opened_by_agent(&self, ws: &Workspace) -> bool {
        let tabs = self.tabs_of(&ws.id);
        let mut terms = tabs
            .iter()
            .filter_map(|t| self.tabs.get(t))
            .filter(|t| t.kind == Kind::Term)
            .peekable();
        ws.starter.is_some() || terms.peek().is_some() && terms.all(|t| t.started_by.is_some())
    }

    /// Fills in who opened the workspaces of a layout from before `starter`, once: later a `None`
    /// means the user's own workspace, whichever tab is first in it. Says whether it did.
    pub fn recall_starters(&mut self, starter_of: impl Fn(&str) -> Option<String>) -> bool {
        if self.starters_recalled {
            return false;
        }
        self.starters_recalled = true;
        for w in &mut self.workspaces {
            if w.starter.is_none() {
                let first = w.root.panes().first().and_then(|p| p.1.first().cloned());
                w.starter = first.and_then(|t| starter_of(&t));
            }
        }
        true
    }

    /// Removes a tab; what its agent opened goes to the agent that opened it, if there is one.
    pub fn remove_tab(&mut self, tab: &str, home: &str) -> Option<Tab> {
        let above = self
            .place_of(tab)
            .and_then(|(ws, _)| self.workspace(&ws)?.starter.clone())
            .filter(|s| s != tab);
        if above.is_some() {
            for w in &mut self.workspaces {
                if w.starter.as_deref() == Some(tab) {
                    w.starter = above.clone();
                }
            }
        }
        self.unplace(tab, home);
        self.tabs.remove(tab)
    }

    /// Moves a tab into a pane.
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
        self.gather();
        Ok(())
    }

    /// Moves a workspace, with all that its agents opened, in front of another one or to the end. It
    /// stays with the session that opened it, and pinned ones stay on top.
    pub fn move_workspace(&mut self, ws: &str, before: Option<&str>) -> Result<(), String> {
        let place = |id: &str| {
            self.workspaces
                .iter()
                .position(|w| w.id == id)
                .ok_or("There is no such workspace")
        };
        let from = place(ws)?;
        let mut to = match before {
            Some(id) => place(id)?,
            None => self.workspaces.len(),
        };
        if from < to {
            to -= 1;
        }
        let w = self.workspaces.remove(from);
        self.workspaces.insert(to, w);
        self.gather();
        Ok(())
    }

    /// The workspace whose agent opened each workspace, where that agent is still in one. Moved
    /// tabs can close a circle; the workspaces in it belong to none.
    pub fn parents(&self) -> BTreeMap<String, String> {
        let direct: BTreeMap<String, String> = self
            .workspaces
            .iter()
            .filter_map(|w| Some((w.id.clone(), self.place_of(w.starter.as_deref()?)?.0)))
            .collect();
        let circles = |ws: &String| {
            let mut at = ws;
            for _ in 0..direct.len() {
                match direct.get(at) {
                    Some(up) if up == ws => return true,
                    Some(up) => at = up,
                    None => return false,
                }
            }
            false
        };
        direct
            .iter()
            .filter(|(ws, _)| !circles(ws))
            .map(|(ws, up)| (ws.clone(), up.clone()))
            .collect()
    }

    /// A workspace and all that stand under it, over any number of levels, itself last.
    pub fn family(&self, ws: &str) -> Vec<String> {
        let parents = self.parents();
        let mut all = vec![ws.to_string()];
        let mut at = 0;
        while let Some(up) = all.get(at).cloned() {
            let below = parents.iter().filter(|(_, parent)| **parent == up);
            all.extend(below.map(|(ws, _)| ws.clone()));
            at += 1;
        }
        all.reverse();
        all
    }

    /// Puts every workspace behind the one that opened it, and the pinned ones first among those
    /// that stand together. The tasks and agents no session is over stand below all of the user's.
    pub fn gather(&mut self) {
        let parents = self.parents();
        let tasks: BTreeSet<String> = self
            .workspaces
            .iter()
            .filter(|w| !parents.contains_key(&w.id) && self.opened_by_agent(w))
            .map(|w| w.id.clone())
            .collect();
        self.workspaces
            .sort_by_key(|w| (tasks.contains(&w.id), !w.pinned));
        let mut left = std::mem::take(&mut self.workspaces);
        let mut open: Vec<Option<String>> = vec![None];
        while let Some(up) = open.last() {
            match left.iter().position(|w| parents.get(&w.id) == up.as_ref()) {
                Some(i) => {
                    let w = left.remove(i);
                    open.push(Some(w.id.clone()));
                    self.workspaces.push(w);
                }
                None => {
                    open.pop();
                }
            }
        }
        self.workspaces.append(&mut left);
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

    /// Drops references to tabs that are gone and gives every tab nothing refers to a workspace.
    pub fn repair(&mut self) {
        self.detached.clear();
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
            .filter(|t| self.place_of(t).is_none())
            .cloned()
            .collect();
        for tab in lost {
            let id = self.new_id("w");
            let pane = self.new_id("n");
            let starter = self.tabs[&tab].started_by.clone();
            self.workspaces.push(Workspace {
                id,
                custom_name: None,
                renamed: false,
                fixed_name: None,
                pinned: false,
                account: String::new(),
                root: Node::leaf(pane, tab),
                starter,
            });
        }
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
        l.move_workspace(&c, Some(&a)).unwrap();
        assert_eq!(order(&l), [c.clone(), a.clone(), b.clone()]);
        l.move_workspace(&c, Some(&b)).unwrap();
        assert_eq!(order(&l), [a.clone(), c.clone(), b.clone()]);
        l.move_workspace(&c, None).unwrap();
        assert_eq!(order(&l), [a.clone(), b.clone(), c.clone()]);
        l.pin(&b, true).unwrap();
        l.move_workspace(&c, Some(&b)).unwrap();
        assert_eq!(order(&l), [b, c, a]);
        assert!(l.move_workspace("none", None).is_err());
    }

    /// `lead` opened `one` and `two`, `one` opened `deep`; `own` and `last` are the user's.
    fn family() -> (Layout, BTreeMap<&'static str, (String, String)>) {
        let mut l = Layout::default();
        let mut made = BTreeMap::new();
        for (name, by) in [
            ("own", None),
            ("lead", None),
            ("last", None),
            ("one", Some("lead")),
            ("two", Some("lead")),
            ("deep", Some("one")),
        ] {
            let (ws, tab) = l.create_workspace(term(HOME), "");
            let w = l.workspace_mut(&ws).unwrap();
            w.custom_name = Some(name.into());
            w.starter = by.map(|b: &str| {
                let (_, tab): &(String, String) = &made[b];
                tab.clone()
            });
            made.insert(name, (ws, tab));
        }
        l.gather();
        (l, made)
    }

    fn names(l: &Layout) -> Vec<String> {
        let name = |w| l.workspace_name(w, HOME);
        l.workspaces.iter().map(name).collect()
    }

    #[test]
    fn opened_agents_stand_under_their_session_and_move_with_it() {
        let (mut l, made) = family();
        let id = |name: &str| made[name].0.as_str();
        assert_eq!(names(&l), ["own", "lead", "one", "deep", "two", "last"]);
        l.move_workspace(id("lead"), Some(id("own"))).unwrap();
        assert_eq!(names(&l), ["lead", "one", "deep", "two", "own", "last"]);
        l.move_workspace(id("lead"), None).unwrap();
        assert_eq!(names(&l), ["own", "last", "lead", "one", "deep", "two"]);
        l.move_workspace(id("two"), Some(id("one"))).unwrap();
        assert_eq!(names(&l), ["own", "last", "lead", "two", "one", "deep"]);
        l.pin(id("one"), true).unwrap();
        assert_eq!(names(&l), ["own", "last", "lead", "one", "deep", "two"]);
        l.pin(id("lead"), true).unwrap();
        assert_eq!(names(&l), ["lead", "one", "deep", "two", "own", "last"]);
    }

    #[test]
    fn who_opened_an_agent_outlives_names_and_a_restart() {
        let (mut l, made) = family();
        for w in &mut l.workspaces {
            w.custom_name = Some("same".into());
        }
        let l: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        let parents = l.parents();
        assert_eq!(parents.len(), 3);
        assert_eq!(parents[&made["one"].0], made["lead"].0);
        assert_eq!(parents[&made["deep"].0], made["one"].0);
    }

    #[test]
    fn what_an_agent_opens_later_stands_under_it_also_after_a_restart() {
        let (mut l, made) = family();
        for (name, by) in [("deep of two", "two"), ("later", "one")] {
            let (ws, _) = l.create_workspace(term(HOME), "");
            let w = l.workspace_mut(&ws).unwrap();
            w.custom_name = Some(name.into());
            w.starter = Some(made[by].1.clone());
            l.gather();
        }
        let stair = [
            "own",
            "lead",
            "one",
            "deep",
            "later",
            "two",
            "deep of two",
            "last",
        ];
        assert_eq!(names(&l), stair);
        let mut l: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        l.gather();
        assert_eq!(names(&l), stair);
        l.remove_tab(&made["one"].1, HOME);
        l.gather();
        assert_eq!(
            names(&l),
            ["own", "lead", "deep", "later", "two", "deep of two", "last"],
            "what a closed agent opened takes its place"
        );
    }

    #[test]
    fn agents_of_a_closed_session_stay() {
        let (mut l, made) = family();
        l.remove_tab(&made["one"].1, HOME);
        l.gather();
        assert_eq!(l.parents()[&made["deep"].0], made["lead"].0);
        assert_eq!(names(&l), ["own", "lead", "deep", "two", "last"]);
        l.remove_tab(&made["lead"].1, HOME);
        l.gather();
        assert!(l.parents().is_empty());
        assert_eq!(names(&l), ["own", "last", "deep", "two"]);
    }

    #[test]
    fn a_circle_of_moved_tabs_loses_no_workspace() {
        let (mut l, made) = family();
        l.workspace_mut(&made["lead"].0).unwrap().starter = Some(made["deep"].1.clone());
        l.workspace_mut(&made["own"].0).unwrap().starter = Some(made["own"].1.clone());
        l.gather();
        assert_eq!(l.workspaces.len(), 6);
        assert_eq!(l.parents().len(), 1, "only `two` hangs on the circle");
    }

    #[test]
    fn tasks_stand_below_the_workspaces_and_are_pinned_among_themselves() {
        let (mut l, made) = family();
        l.workspace_mut(&made["own"].0).unwrap().starter = Some(DESKTOP.into());
        l.workspace_mut(&made["lead"].0).unwrap().starter = Some(format!("@mac/{DESKTOP}"));
        l.pin(&made["lead"].0, true).unwrap();
        let order = ["last", "lead", "one", "deep", "two", "own"];
        assert_eq!(names(&l), order);
        l.move_workspace(&made["own"].0, Some(&made["last"].0))
            .unwrap();
        let mut l: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        l.gather();
        assert_eq!(names(&l), order);
        assert!(l.workspace(&made["own"].0).unwrap().by_desktop_app());
        assert!(!l.workspace(&made["one"].0).unwrap().by_desktop_app());
    }

    #[test]
    fn a_workspace_of_the_user_stays_theirs_with_the_terminal_of_an_agent_in_it() {
        let mut l = Layout::default();
        let (ws, own) = l.create_workspace(term(HOME), "");
        let opened = |l: &Layout| l.opened_by_agent(l.workspace(&ws).unwrap());
        assert!(!opened(&l));
        l.tabs.get_mut(&own).unwrap().started_by = Some("lead".into());
        assert!(opened(&l), "its session is gone");
        let tab = l.insert(term(HOME));
        if let Node::Pane { tabs, .. } = &mut l.workspace_mut(&ws).unwrap().root {
            tabs.push(tab);
        }
        assert!(!opened(&l), "a terminal of the user stands in it");
        l.workspace_mut(&ws).unwrap().starter = Some(DESKTOP.into());
        assert!(opened(&l));
    }

    #[test]
    fn starters_are_recalled_only_once() {
        let (l, made) = family();
        let mut old = serde_json::to_value(&l).unwrap();
        old.as_object_mut().unwrap().remove("starters_recalled");
        for w in old["workspaces"].as_array_mut().unwrap() {
            w.as_object_mut().unwrap().remove("starter");
        }
        let mut l: Layout = serde_json::from_value(old).unwrap();
        let lead = made["lead"].1.clone();
        let starter_of = |tab: &str| (tab == made["one"].1).then(|| lead.clone());
        assert!(l.recall_starters(starter_of));
        assert_eq!(l.parents()[&made["one"].0], made["lead"].0);

        l.workspace_mut(&made["one"].0).unwrap().starter = None;
        let mut l: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert!(!l.recall_starters(starter_of));
        assert!(l.parents().is_empty());
    }

    #[test]
    fn a_layout_of_an_earlier_version_loads() {
        let (l, _) = family();
        let mut old = serde_json::to_value(&l).unwrap();
        for w in old["workspaces"].as_array_mut().unwrap() {
            w.as_object_mut().unwrap().remove("starter");
        }
        let mut l: Layout = serde_json::from_value(old).unwrap();
        let before = names(&l);
        l.gather();
        assert!(l.parents().is_empty());
        assert_eq!(names(&l), before);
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
        l.detached.push("p-lost".into());
        l.repair();
        assert_eq!(l.workspaces.len(), 2);
        assert!(l.place_of("p-lost").is_some());
        assert!(l.place_of(&a).is_some());
    }
}
