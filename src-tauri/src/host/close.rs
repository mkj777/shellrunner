//! Closing by the user: a workspace takes along every agent that stands under it in the sidebar, or
//! leaves them open if the user says so. Whatever ends by itself goes through `drop_tab` alone and
//! leaves them open too.

use super::Core;

const RUNNING: &str = "agent_running: an agent is still working there";

impl Core {
    pub(super) fn close_workspace(&mut self, ws: &str, force: bool) -> Result<(), String> {
        let family = self.layout.family(ws);
        let tabs = family.iter().flat_map(|w| self.layout.tabs_of(w));
        self.close_all(tabs.collect(), force)
    }

    /// Closes only the workspace itself; what stands under it stays open and runs on.
    pub(super) fn close_workspace_alone(&mut self, ws: &str, force: bool) -> Result<(), String> {
        self.close_all(self.layout.tabs_of(ws), force)
    }

    /// Closes a tab; the last one of a workspace closes the workspace.
    pub(super) fn close_tab(&mut self, tab: &str, force: bool) -> Result<(), String> {
        if !self.layout.tabs.contains_key(tab) {
            return Err("There is no such tab".into());
        }
        match self.layout.place_of(tab) {
            Some((ws, _)) if self.layout.tabs_of(&ws).len() == 1 => {
                self.close_workspace(&ws, force)
            }
            _ => self.close_all(vec![tab.to_string()], force),
        }
    }

    fn close_all(&mut self, tabs: Vec<String>, force: bool) -> Result<(), String> {
        if !force && self.working_agent(&tabs) {
            return Err(RUNNING.into());
        }
        for tab in tabs {
            self.drop_tab(&tab);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Term;
    use crate::model::{Agent, Tab};
    use std::collections::HashMap;

    struct Stage {
        core: Core,
        made: HashMap<&'static str, (String, String)>,
        root: std::path::PathBuf,
        _messages: std::sync::mpsc::Receiver<crate::host::Msg>,
        _runtime: tokio::runtime::Runtime,
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            crate::paths::TEST_ROOT.set(None);
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// Two sessions with subagents: `deep` was opened by `one`, `asleep` does not run.
    fn stage() -> Stage {
        let root = std::env::temp_dir().join(format!("sr-close-{}", crate::bus::unique()));
        crate::paths::TEST_ROOT.set(Some(root.clone()));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let (tx, _messages) = std::sync::mpsc::channel();
        let mut stage = Stage {
            core: Core::new(tx, runtime.handle().clone()),
            made: HashMap::new(),
            root,
            _messages,
            _runtime: runtime,
        };
        for (name, starter) in [
            ("main", None),
            ("one", Some("main")),
            ("deep", Some("one")),
            ("asleep", Some("main")),
            ("other", None),
            ("its one", Some("other")),
            ("its two", Some("other")),
        ] {
            let starter = starter.map(|s| stage.made[s].1.clone());
            let core = &mut stage.core;
            let tab = Tab {
                agent: Some(Agent::default()),
                ..Tab::default()
            };
            let (ws, tab) = core.layout.create_workspace(tab, ".claude");
            core.layout.workspace_mut(&ws).unwrap().starter = starter;
            match name {
                "asleep" => core.put_to_sleep(&tab),
                _ => {
                    core.terms.insert(tab.clone(), Term::new());
                }
            }
            stage.made.insert(name, (ws, tab));
        }
        stage.core.layout.gather();
        stage
    }

    impl Stage {
        fn works(&mut self, name: &str) {
            let term = self.core.terms.get_mut(&self.made[name].1);
            term.unwrap().status = "working".into();
        }

        fn left(&self) -> Vec<&str> {
            let tabs = &self.core.layout.tabs;
            let made = self.made.iter();
            let mut left: Vec<&str> = made
                .filter(|(_, (_, tab))| tabs.contains_key(tab))
                .map(|(name, _)| *name)
                .collect();
            left.sort_unstable();
            left
        }
    }

    const OTHERS: [&str; 3] = ["its one", "its two", "other"];

    #[test]
    fn a_workspace_closes_with_all_under_it_and_with_nothing_else() {
        let mut s = stage();
        let (ws, _) = s.made["main"].clone();
        s.core.close_workspace(&ws, false).unwrap();
        assert_eq!(s.left(), OTHERS);
        assert_eq!(s.core.terms.len(), 3);
        assert!(s.core.asleep.is_empty());
    }

    #[test]
    fn closing_the_last_tab_closes_the_workspace_and_one_of_several_does_not() {
        let mut s = stage();
        let (ws, first) = s.made["main"].clone();
        let layout = &mut s.core.layout;
        let second = layout.add_tab(&ws, None, Tab::default(), "").unwrap();
        s.core.close_tab(&second, false).unwrap();
        assert_eq!(s.left().len(), 7);
        s.core.close_tab(&first, false).unwrap();
        assert_eq!(s.left(), OTHERS);
        assert!(s.core.close_tab(&first, false).is_err());
    }

    #[test]
    fn work_anywhere_under_a_workspace_is_asked_about_and_nothing_closes_before_the_yes() {
        let mut s = stage();
        s.works("deep");
        let (ws, tab) = s.made["main"].clone();
        for asked in [
            s.core.close_workspace(&ws, false),
            s.core.close_tab(&tab, false),
        ] {
            assert!(asked.unwrap_err().starts_with("agent_running"));
            assert_eq!(s.left().len(), 7);
        }
        s.core.close_workspace(&ws, true).unwrap();
        assert_eq!(s.left(), OTHERS);
    }

    #[test]
    fn work_elsewhere_is_not_asked_about() {
        let mut s = stage();
        s.works("its one");
        let (ws, _) = s.made["main"].clone();
        s.core.close_workspace(&ws, false).unwrap();
        assert_eq!(s.left(), OTHERS);
    }

    #[test]
    fn a_subagent_closes_alone_and_its_session_stays() {
        let mut s = stage();
        let (ws, _) = s.made["asleep"].clone();
        s.core.close_workspace(&ws, false).unwrap();
        assert_eq!(s.left().len(), 6);
        assert!(s.left().contains(&"main"));
    }

    #[test]
    fn a_workspace_closes_alone_and_what_stands_under_it_runs_on() {
        let mut s = stage();
        s.works("one");
        let (ws, first) = s.made["main"].clone();
        let layout = &mut s.core.layout;
        layout.add_tab(&ws, None, Tab::default(), "").unwrap();
        s.core.close_workspace_alone(&ws, false).unwrap();
        assert!(s.core.layout.workspace(&ws).is_none());
        assert!(!s.core.layout.tabs.contains_key(&first));
        let left = ["asleep", "deep", "its one", "its two", "one", "other"];
        assert_eq!(s.left(), left);
        assert_eq!(s.core.terms[&s.made["one"].1].status, "working");
        assert!(s.core.asleep.contains(&s.made["asleep"].1));
        let layout = &s.core.layout;
        let parents = layout.parents();
        for name in ["one", "asleep"] {
            let ws = &s.made[name].0;
            assert!(!parents.contains_key(ws));
            assert!(layout.opened_by_agent(layout.workspace(ws).unwrap()));
        }
        assert_eq!(parents[&s.made["deep"].0], s.made["one"].0);
    }

    #[test]
    fn a_workspace_that_works_itself_is_asked_about_before_it_closes_alone() {
        let mut s = stage();
        s.works("main");
        let (ws, _) = s.made["main"].clone();
        let asked = s.core.close_workspace_alone(&ws, false);
        assert!(asked.unwrap_err().starts_with("agent_running"));
        assert_eq!(s.left().len(), 7);
        s.core.close_workspace_alone(&ws, true).unwrap();
        assert_eq!(s.left().len(), 6);
    }

    #[test]
    fn a_session_that_ends_by_itself_or_sleeps_leaves_its_subagents_open() {
        let mut s = stage();
        let (_, other) = s.made["other"].clone();
        s.core.put_to_sleep_now(&other);
        assert_eq!(s.left().len(), 7);
        let (_, main) = s.made["main"].clone();
        s.core.exited(&main, Some(1));
        s.core.terms.get_mut(&main).unwrap().exit_at = Some(0.0);
        s.core.tick();
        assert_eq!(
            s.left(),
            ["asleep", "deep", "its one", "its two", "one", "other"]
        );
    }
}
