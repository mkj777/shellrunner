//! What an agent that the chef started may do by itself, and what always waits for the user.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const READ: u8 = 1;
pub const BUILD: u8 = 2;

pub fn name(level: u8) -> &'static str {
    if level <= READ {
        "Read"
    } else {
        "Build"
    }
}

pub fn does(level: u8) -> &'static str {
    if level <= READ {
        "read and run commands that change nothing"
    } else {
        "edit files, run tests and commit locally"
    }
}

const BLOCKED: [&str; 5] = [
    "Pushing to the default branch, force-pushing the default branch or someone else's branch, \
     merging pull requests, pushing tags and publishing releases: the user approves each \
     through shellrunner. Pushing your own feature branch (also the first time and with \
     --force-with-lease), opening a pull request, commits to the branch of an open pull request, rebases, fixes for review \
     comments and reruns of checks need no approval",
    "Deleting data that cannot be restored: databases, backups, repositories, remote \
     branches, or files the session did not create itself",
    "Spending money: buying, booking, upgrading a plan or creating paid resources",
    "Creating, reading out or changing credentials, secrets, accounts or permissions",
    "Sending mails, applications, posts or other messages to people",
];

const GH: [(&str, &[&str]); 5] = [
    ("pr", &["ready", "merge"]),
    ("release", &["create", "edit", "upload", "delete"]),
    (
        "repo",
        &["create", "delete", "edit", "rename", "archive", "fork"],
    ),
    ("secret", &["set", "delete"]),
    (
        "auth",
        &["login", "logout", "token", "refresh", "setup-git"],
    ),
];

/// The words of each simple command in a shell line, without leading variable assignments.
fn simple_commands(line: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let end = |word: &mut String, words: &mut Vec<String>| {
        if !word.is_empty() {
            words.push(std::mem::take(word));
        }
    };
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None => match c {
                '\'' | '"' => quote = Some(c),
                ' ' | '\t' => end(&mut word, &mut words),
                ';' | '&' | '|' | '\n' | '\r' | '(' | ')' | '{' | '}' | '`' | '$' => {
                    end(&mut word, &mut words);
                    if !words.is_empty() {
                        out.push(std::mem::take(&mut words));
                    }
                }
                _ => word.push(c),
            },
        }
    }
    end(&mut word, &mut words);
    if !words.is_empty() {
        out.push(words);
    }
    for words in &mut out {
        let skip = words
            .iter()
            .take_while(|w| {
                w.contains('=') && !w.starts_with('-')
                    || ["sudo", "env", "command", "builtin", "nohup", "time", "&"]
                        .contains(&w.as_str())
            })
            .count();
        words.drain(..skip);
        for w in words.iter_mut() {
            *w = w.to_ascii_lowercase();
        }
    }
    out
}

fn program(word: &str) -> &str {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    base.strip_suffix(".exe").unwrap_or(base)
}

/// The checked out and the default branch of a folder, lowercase like the words of a command.
fn branches(dir: &Path) -> (Option<String>, Option<String>) {
    let ask = |name: &str| {
        let dir = dir.to_string_lossy();
        crate::agent_cli::git(&dir, &["symbolic-ref", "--short", "-q", name])
            .map(|b| b.to_ascii_lowercase())
    };
    let default = ask("refs/remotes/origin/HEAD")
        .map(|b| b.strip_prefix("origin/").map(str::to_owned).unwrap_or(b));
    (ask("HEAD"), default)
}

/// The branch a `git checkout` or `git switch` leaves checked out; none where it restores files.
fn switched_to(args: &[&str], dir: &Path) -> Option<String> {
    let after = args
        .iter()
        .position(|w| matches!(*w, "checkout" | "switch"))?
        + 1;
    let args = &args[after..];
    if args.contains(&"--") {
        return None;
    }
    if let Some(new) = args.iter().position(|w| matches!(*w, "-b" | "-c")) {
        return args.get(new + 1).map(|w| w.to_string());
    }
    let named: Vec<&&str> = args.iter().filter(|w| !w.starts_with('-')).collect();
    let [branch] = named.as_slice() else {
        return None;
    };
    let full = format!("refs/heads/{branch}");
    let dir = dir.to_string_lossy();
    crate::agent_cli::git(&dir, &["rev-parse", "--verify", "-q", &full]).map(|_| branch.to_string())
}

/// What a push does that the words alone do not show: it writes the default branch without
/// naming it, or forces a branch other than the checked out one.
fn gated_target(args: &[&str], current: Option<&str>, default: Option<&str>) -> Option<String> {
    let after = args.iter().position(|w| *w == "push")? + 1;
    let mut force = false;
    let mut named: Vec<&str> = Vec::new();
    let mut value = false;
    for w in &args[after..] {
        if std::mem::take(&mut value) {
            continue;
        }
        if matches!(
            *w,
            "-o" | "--push-option" | "--repo" | "--receive-pack" | "--exec"
        ) {
            value = true;
        } else if w.starts_with("--") {
            force |= *w == "--force" || w.starts_with("--force-with-lease");
        } else if w.starts_with('-') {
            force |= w.contains('f');
        } else {
            named.push(w);
        }
    }
    let mut targets: Vec<Option<&str>> = named
        .iter()
        .skip(1)
        .map(|w| {
            force |= w.starts_with('+');
            let w = w.trim_start_matches('+');
            let w = w.rsplit(':').next().unwrap_or(w);
            match w.strip_prefix("refs/heads/").unwrap_or(w) {
                "head" | "@" => current,
                w => Some(w),
            }
        })
        .collect();
    if targets.is_empty() {
        targets.push(current);
    }
    for target in targets {
        let Some(target) = target else {
            return Some("git push of a branch that cannot be told".into());
        };
        if matches!(target, "main" | "master") || Some(target) == default {
            return Some("git push to the main branch".into());
        }
        if force && Some(target) != current {
            return Some("git force push to a branch that is not checked out here".into());
        }
    }
    None
}

/// Whether a `git push` publishes a tag, deletes a remote branch or writes to the main branch.
fn gated_push(args: Vec<&str>) -> Option<String> {
    let tag = |w: &str| {
        let v = w.strip_prefix('v').unwrap_or(w);
        v.split('.').count() >= 2
            && v.split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    for w in &args {
        let target = w.trim_start_matches('+');
        let target = target.rsplit(':').next().unwrap_or(target);
        let target = target.strip_prefix("refs/heads/").unwrap_or(target);
        if matches!(*w, "--all" | "--branches") {
            return Some("git push of every branch".into());
        }
        if matches!(
            *w,
            "--tags" | "--follow-tags" | "--mirror" | "--delete" | "-d"
        ) || w.contains("refs/tags/")
            || tag(w)
        {
            return Some("git push of a tag or a deletion".into());
        }
        if w.starts_with(':') && w.len() > 1 {
            return Some("git push that deletes a remote branch".into());
        }
        if !w.starts_with('-') && matches!(target, "main" | "master") {
            return Some("git push to the main branch".into());
        }
    }
    None
}

/// A word without the quotes and slashes a wrapper may put around a command.
fn unwrap_arg(word: &str) -> String {
    word.trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .to_string()
}

/// Whether the words of a `gh api` call use a method that writes.
fn writes(words: &[String]) -> bool {
    words.iter().skip(1).any(|w| {
        matches!(
            w.as_str(),
            "-x" | "--method" | "-f" | "--field" | "-F" | "--raw-field" | "--input"
        ) || w.starts_with("--method=")
            || w.starts_with("-x")
    })
}

/// Opening a pull request through the API, which asks nobody: one post to the pulls of a repository.
fn opens_pull_request(words: &[String]) -> bool {
    let mut method = None;
    let mut paths: Vec<&str> = Vec::new();
    let mut value_of: Option<&str> = None;
    for w in words.iter().skip(2).map(String::as_str) {
        if let Some(flag) = value_of.take() {
            if matches!(flag, "-x" | "--method") {
                method = Some(w);
            }
        } else if let Some(m) = w
            .strip_prefix("--method=")
            .or_else(|| w.strip_prefix("-x").filter(|m| !m.is_empty()))
        {
            method = Some(m);
        } else if matches!(w, "--input" | "--jq" | "-q" | "--template" | "-t") {
            return false;
        } else if w.starts_with('-') {
            if matches!(
                w,
                "-x" | "--method"
                    | "-f"
                    | "-F"
                    | "--field"
                    | "--raw-field"
                    | "-h"
                    | "--header"
                    | "--hostname"
            ) {
                value_of = Some(w);
            }
        } else {
            paths.push(w.trim_matches('/'));
        }
    }
    let to_pulls = matches!(paths.as_slice(), [p] if p.starts_with("repos/") && p.ends_with("/pulls") && p.matches('/').count() == 3);
    to_pulls && method.is_none_or(|m| m == "post")
}

/// Answering and resolving the threads of a review, which asks nobody.
fn replies_to_review(command: &str) -> bool {
    let c = command.to_ascii_lowercase();
    let nothing_else = [
        "create", "merge", "delete", "update", "close", "transfer", "archive", "reopen", "revoke",
    ];
    let thread = c.contains("resolvereviewthread")
        || c.contains("addpullrequestreviewthreadreply")
        || (c.contains("/pulls/") && c.contains("/comments/") && c.contains("/replies"));
    thread && !nothing_else.iter().any(|w| c.contains(w))
}

/// What in a shell command reaches beyond this computer or is the user's to decide; none if nothing.
#[cfg(test)]
fn gated(command: &str) -> Option<String> {
    scan(command, None, false)
}

/// Like `gated`, and also judges pushes by the branches of the folder the command runs in.
pub fn gated_in(command: &str, cwd: &str) -> Option<String> {
    scan(command, Some(PathBuf::from(cwd)), false)
}

/// `redirected` holds once the line, or one around it, points git at another repository.
fn scan(command: &str, mut dir: Option<PathBuf>, redirected: bool) -> Option<String> {
    let mut switched: Option<String> = None;
    let line = command
        .to_ascii_lowercase()
        .replace(['"', '\'', '`', '\\'], "");
    let redirected = redirected
        || [
            "git_dir",
            "git_work_tree",
            "git_common_dir",
            "--git-dir",
            "--work-tree",
            "core.worktree",
        ]
        .iter()
        .any(|w| line.contains(w));
    for words in simple_commands(command) {
        let Some(first) = words.first() else { continue };
        let rest = || words.iter().skip(1).map(String::as_str);
        match program(first) {
            "cd" | "pushd" | "set-location" => {
                // A target the words do not show, as an unquoted variable, is no folder.
                let to = rest().next_back().unwrap_or("?");
                dir = dir.map(|d| d.join(to));
            }
            "git" if rest().any(|w| w == "push") => {
                let args: Vec<&str> = rest().collect();
                if let Some(what) = gated_push(args.clone()) {
                    return Some(what);
                }
                if let Some(dir) = &dir {
                    if redirected {
                        return Some("git push to a redirected repository".into());
                    }
                    let other = args
                        .windows(2)
                        .find(|w| w[0] == "-c" && !w[1].contains('='))
                        .map(|w| dir.join(w[1]));
                    let (current, default) = branches(other.as_deref().unwrap_or(dir));
                    let current = switched.clone().or(current);
                    if let Some(what) = gated_target(&args, current.as_deref(), default.as_deref())
                    {
                        return Some(what);
                    }
                }
            }
            "git" if rest().any(|w| w == "checkout" || w == "switch") => {
                if let Some(dir) = &dir {
                    let args: Vec<&str> = rest().collect();
                    switched = switched_to(&args, dir).or(switched);
                }
            }
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "fish" | "pwsh" | "powershell" | "cmd"
            | "eval" | "xargs" | "timeout" | "nice" | "watch" => {
                if let Some(what) = rest().find_map(|w| {
                    scan(w, dir.clone(), redirected)
                        .or_else(|| scan(&unwrap_arg(w), dir.clone(), redirected))
                }) {
                    return Some(what);
                }
                let all = rest().collect::<Vec<_>>().join(" ");
                if let Some(what) = scan(&all, dir.clone(), redirected) {
                    return Some(what);
                }
            }
            "gh" => {
                let mut args: Vec<&str> = Vec::new();
                let mut skip = false;
                for w in rest() {
                    if std::mem::take(&mut skip) {
                        continue;
                    }
                    if matches!(w, "-r" | "--repo" | "--hostname") {
                        skip = true;
                    } else if !w.starts_with('-') {
                        args.push(w);
                    }
                }
                if args.first() == Some(&"api")
                    && writes(&words)
                    && !replies_to_review(&words.join(" "))
                    && !opens_pull_request(&words)
                {
                    return Some("gh api".into());
                }
                for (group, actions) in GH {
                    if args.first() == Some(&group)
                        && args.get(1).is_some_and(|a| actions.contains(a))
                    {
                        return Some(format!("gh {group} {}", args[1]));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The `--settings` of a session at `level`. They only add to the user's own settings:
/// `gate` is the hook that asks shellrunner before anything that `gated` names runs.
pub fn settings(level: u8, gate: &str) -> Value {
    let mut deny: Vec<&str> = Vec::new();
    let mut blocked: Vec<String> = vec!["$defaults".into()];
    if level <= READ {
        deny.extend([
            "Edit",
            "Write",
            "NotebookEdit",
            "mcp__shellrunner__codex_start",
            "mcp__shellrunner__start_agent",
            "Bash(git commit *)",
            "PowerShell(git commit *)",
        ]);
        blocked.push(
            "Changing anything: this session may only read. Creating, changing or deleting \
             files, installing and committing are not allowed"
                .into(),
        );
    }
    blocked.extend(BLOCKED.map(String::from));
    json!({
        "permissions": {"deny": deny},
        "autoMode": {"soft_deny": blocked},
        "hooks": {"PreToolUse": [{
            "matcher": "Bash|PowerShell",
            "hooks": [{"type": "command", "command": gate, "timeout": 30}]
        }]},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_leaves_the_computer_is_gated_wherever_it_hides() {
        for cmd in [
            "git push origin main",
            "gh -R o/r pr merge 5",
            "gh pr create --fill && gh pr merge --auto",
            "gh api graphql -f query='mutation { createPullRequest(input:{repositoryId:\"x\"}) { pullRequest { id } } }'",
            "gh api graphql -f query='mutation { createPullRequest(input:{}) { pullRequest { id } } createRef(input:{name:\"refs/tags/v1\"}) { ref { id } } }'",
            "gh api graphql -f query='mutation { createPullRequest(input:{}) { clientMutationId } createRelease(input:{}) { clientMutationId } }'",
            "gh api -X POST repos/o/r/pulls -f title=t && gh api -X POST repos/o/r/git/refs -f ref=refs/tags/v1",
            "gh api -X POST repos/o/r/pulls repos/o/r/releases -f tag_name=v1",
            "gh api -XDELETE repos/o/r/pulls",
            "gh api -X POST repos/o/r/pulls; gh api -X POST repos/o/r/releases -f tag_name=v1",
            "gh pr create --fill; git push origin main",
            "gh pr merge 5 --auto",
            "gh --hostname h.example release create v1",
            "bash -c \"git push origin main\"",
            "sh -c 'gh pr merge 3'",
            "eval \"git push --tags\"",
            "pwsh -Command \"gh pr create --fill && gh pr merge 4\"",
            "xargs gh pr merge",
            "git -C ../app push -u origin HEAD:master",
            "cd app && GIT_SSH=x git push --tags",
            "echo $(git push --force origin main)",
            "C:/Git/bin/git.exe push origin main",
            "gh pr merge 31 --squash",
            "gh api -X POST repos/o/r/pulls/3/merge",
            "gh release create v1.0.0",
            "gh api -X PUT repos/o/r/pulls/3/merge",
            "git push origin v0.6.0",
            "git push --tags",
            "git push origin :feat/old",
            "git push origin --delete feat/old",
            "git push origin HEAD:main",
            "npm test; gh pr ready 4",
            "git status | git push origin main",
        ] {
            assert!(gated(cmd).is_some(), "{cmd}");
        }
        for cmd in [
            "git status",
            "git commit -m 'git push later'",
            "echo \"gh pr merge\"",
            "gh pr create --fill",
            "gh --repo o/r pr create --fill --base main",
            "pwsh -Command \"gh pr create --fill\"",
            "gh api repos/o/r/pulls -f title=t -f head=feat/x -f base=main",
            "gh api -X POST repos/o/r/pulls -f title=t",
            "gh api -XPOST repos/o/r/pulls -f title=t",
            "gh pr view 31",
            "gh pr checks 31",
            "git push --force-with-lease origin feat/chef",
            "git push -u origin feat/chef",
            "gh pr edit 31 --body x",
            "gh run rerun 77",
            "gh workflow run ci.yml",
            "gh api -X POST repos/o/r/pulls/3/comments/9/replies -f body=ok",
            "gh api graphql -f query='mutation { resolveReviewThread(input:{threadId:\"x\"}) { thread { id } } }'",
            "gh api repos/o/r/pulls",
            "git log --grep=push",
            "cargo test",
        ] {
            assert_eq!(gated(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn a_push_is_judged_by_the_branch_it_moves() {
        let judged = |cmd: &str, current: &str| {
            let args: Vec<&str> = cmd.split(' ').skip(1).collect();
            gated_push(args.clone()).or_else(|| gated_target(&args, Some(current), Some("trunk")))
        };
        for cmd in [
            "git push",
            "git push -u origin feat/x",
            "git push origin head",
            "git push --force",
            "git push -f origin feat/x",
            "git push --force-with-lease origin head",
            "git push origin +feat/x",
        ] {
            assert_eq!(judged(cmd, "feat/x"), None, "{cmd}");
        }
        for (cmd, current) in [
            ("git push", "main"),
            ("git push", "trunk"),
            ("git push origin head", "main"),
            ("git push origin trunk", "feat/x"),
            ("git push -f origin theirs", "feat/x"),
            ("git push origin +theirs", "feat/x"),
            ("git push --force-with-lease origin feat/x:theirs", "feat/x"),
            ("git push --all origin", "feat/x"),
            ("git push origin +main", "feat/x"),
        ] {
            assert!(judged(cmd, current).is_some(), "{cmd} on {current}");
        }
    }

    #[test]
    fn the_folder_tells_which_branch_a_push_moves() {
        let dir = std::env::temp_dir().join(format!("shellrunner-gate-{}", crate::bus::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let repo = dir.to_string_lossy().into_owned();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "a",
            ],
        ] {
            assert!(crate::agent_cli::git(&repo, args).is_some(), "{args:?}");
        }
        for cmd in [
            "git checkout -q -b feat/y && git push -u origin feat/y",
            "git push origin feat/y",
        ] {
            assert_eq!(gated_in(cmd, &repo), None, "{cmd}");
        }
        for cmd in [
            "git push",
            "git checkout -- a.txt && git push",
            "bash -c 'git push'",
            "git push -f origin theirs",
            "cd \"$APP\" && git push",
            "cd $APP && git push",
            "cd ~/app; git push origin head",
            "git --git-dir=../x/.git push",
            "GIT_DIR=../x/.git git push",
            "export GIT_DIR=../x/.git; git push",
            "$env:GIT_WORK_TREE='../x'; git push",
            "GIT_DIR=../x/.git bash -c 'git push'",
            "export GIT_DIR=../x/.git; sh -c 'git push origin feat/y'",
            "GIT_DIR=../x/.git git push origin trunk",
            "export GIT_D\"\"IR=../x/.git; git push origin feat/y",
            "git -c core.worktree=../x push",
        ] {
            assert!(gated_in(cmd, &repo).is_some(), "{cmd}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reading_cannot_edit_and_building_can() {
        let deny = |level| settings(level, "gate")["permissions"]["deny"].clone();
        for tool in [
            "Edit",
            "Write",
            "NotebookEdit",
            "mcp__shellrunner__codex_start",
        ] {
            assert!(
                deny(READ).as_array().unwrap().iter().any(|d| d == tool),
                "{tool}"
            );
        }
        assert_eq!(deny(BUILD), json!([]));
    }

    #[test]
    fn every_level_keeps_the_built_in_checks_and_asks_the_gate() {
        for level in [READ, BUILD] {
            let s = settings(level, "'x' agent gate");
            assert_eq!(s["autoMode"]["soft_deny"][0], "$defaults");
            assert!(s["autoMode"]["allow"].is_null());
            assert!(s["permissions"]["allow"].is_null());
            assert_eq!(
                s["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
                "'x' agent gate"
            );
            assert!(!s.to_string().contains("bypassPermissions"));
        }
    }
}
