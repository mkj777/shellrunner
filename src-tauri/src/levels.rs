//! What an agent that was started for the user may do by itself, and what always waits for the user.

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
     comments, plain answers in the review threads of the session's own repository and reruns of \
     checks need no approval",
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

/// Words in front of a command that do not change which program runs.
const SKIPPED: [&str; 18] = [
    "sudo", "env", "command", "builtin", "nohup", "time", "&", "if", "then", "elif", "else",
    "while", "until", "do", "!", "exec", "coproc", "stdbuf",
];

/// Programs that run the command they are given.
const WRAPPERS: [&str; 14] = [
    "bash",
    "sh",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "pwsh",
    "powershell",
    "cmd",
    "eval",
    "xargs",
    "timeout",
    "nice",
    "watch",
];

/// Whether a word starts a command the gate looks at.
fn looked_at(word: &str) -> bool {
    matches!(program(word), "git" | "gh") || WRAPPERS.contains(&program(word))
}

/// The words of each simple command in a shell line, without leading variable assignments.
/// `escapes` reads a backslash as bash does; PowerShell takes it as a plain character.
fn simple_commands(line: &str, escapes: bool) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let end = |word: &mut String, words: &mut Vec<String>| {
        if !word.is_empty() {
            words.push(std::mem::take(word));
        }
    };
    let mut escaped = false;
    for c in line.chars() {
        if std::mem::take(&mut escaped) {
            word.push(c);
            continue;
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if escapes && c == '\\' => escaped = true,
            Some(_) => word.push(c),
            None if escapes && c == '\\' => escaped = true,
            None => match c {
                '\'' | '"' => quote = Some(c),
                ' ' | '\t' => end(&mut word, &mut words),
                '{' | '}' if !word.is_empty() => word.push(c),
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
            .take_while(|w| w.contains('=') && !w.starts_with('-') || SKIPPED.contains(&w.as_str()))
            .count();
        words.drain(..skip);
        for w in words.iter_mut() {
            *w = w.to_ascii_lowercase();
        }
        let first = words.first().map(|w| program(w).to_string());
        let moves = matches!(first.as_deref(), Some("cd" | "pushd" | "set-location"));
        if let Some(at) = words.iter().position(|w| looked_at(w)).filter(|_| !moves) {
            words.drain(..at);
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

fn version_tag(w: &str) -> bool {
    let v = w.strip_prefix('v').unwrap_or(w);
    v.split('.').count() >= 2
        && v.split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The version tag of a line that is exactly one step of a release: pushing one version tag, or
/// publishing the drafted release of one.
pub fn release_step(command: &str) -> Option<&str> {
    // The line as the shell gets it: short, printable ASCII, nothing that joins or rewrites it.
    let plain = command.len() <= 200 && command.bytes().all(|b| (b' '..=b'~').contains(&b));
    if !plain || has_variables(command) || command.contains([';', '&', '|', '\'', '"', '#', '^']) {
        return None;
    }
    let words: Vec<&str> = command.split(' ').filter(|w| !w.is_empty()).collect();
    let tag = match words.as_slice() {
        ["git", "push", "origin", tag] => tag.strip_prefix("refs/tags/").unwrap_or(tag),
        ["gh", "release", "edit", tag, "--draft=false"]
        | ["gh", "release", "edit", tag, "--draft=false", "--latest"] => tag,
        _ => return None,
    };
    version_tag(tag).then_some(tag)
}

/// Whether a `git push` publishes a tag, deletes a remote branch or writes to the main branch.
fn gated_push(args: Vec<&str>) -> Option<String> {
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
            || version_tag(w)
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
        let short = w.starts_with('-') && !w.starts_with("--");
        short && (w.contains('x') || w.contains('f'))
            || ["--method", "--field", "--raw-field", "--input"]
                .iter()
                .any(|flag| {
                    w.strip_prefix(flag)
                        .is_some_and(|v| v.is_empty() || v.starts_with('='))
                })
    })
}

/// A `gh api` call taken apart; none once its body comes from elsewhere or its answer is worked on.
#[derive(Default)]
struct ApiCall<'a> {
    method: Option<&'a str>,
    paths: Vec<&'a str>,
    fields: Vec<&'a str>,
    /// Every other flag.
    others: Vec<&'a str>,
}

fn api_call(words: &[String]) -> Option<ApiCall<'_>> {
    let mut call = ApiCall::default();
    let mut value_of: Option<&str> = None;
    for w in words.iter().skip(2).map(String::as_str) {
        if let Some(flag) = value_of.take() {
            match flag {
                "-x" | "--method" => call.method = Some(w),
                "-f" | "--field" | "--raw-field" => {
                    if w.split_once('=').is_none_or(|(_, v)| v.starts_with('@')) {
                        return None;
                    }
                    call.fields.push(w)
                }
                _ => call.others.push(flag),
            }
        } else if let Some(m) = w
            .strip_prefix("--method=")
            .or_else(|| w.strip_prefix("-x").filter(|m| !m.is_empty()))
        {
            call.method = Some(m);
        } else if matches!(w, "--input" | "--jq" | "-q" | "--template" | "-t") {
            return None;
        } else if matches!(
            w,
            "-x" | "--method" | "-f" | "--field" | "--raw-field" | "-h" | "--header" | "--hostname"
        ) {
            value_of = Some(w);
        } else if w.starts_with('-') {
            call.others.push(w);
        } else {
            call.paths.push(w.trim_matches('/'));
        }
    }
    Some(call)
}

/// Opening a pull request through the API, which asks nobody: one post to the pulls of a repository.
fn opens_pull_request(words: &[String]) -> bool {
    let Some(call) = api_call(words) else {
        return false;
    };
    matches!(call.paths.as_slice(), [p] if p.starts_with("repos/") && p.ends_with("/pulls") && p.matches('/').count() == 3)
        && call.method.is_none_or(|m| m == "post")
        && call.others.is_empty()
}

/// Answering a review comment, which asks nobody: one post of a text to the replies of a comment
/// in the repository `own`.
fn replies_to_comment(words: &[String], own: &str) -> bool {
    let Some(call) = api_call(words) else {
        return false;
    };
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let target = |path: &str| {
        let parts: Vec<&str> = path.split('/').collect();
        matches!(parts.as_slice(), ["repos", owner, repo, "pulls", pr, "comments", id, "replies"]
            if format!("{owner}/{repo}") == own && number(pr) && number(id))
    };
    matches!(call.paths.as_slice(), [p] if target(p))
        && call.method.is_none_or(|m| m == "post")
        && matches!(call.fields.as_slice(), [body] if body.starts_with("body="))
        && call.others.is_empty()
}

/// Whether a shell would put something in place of a part of the line, or bash and PowerShell
/// could read it differently: anything but ASCII, a backslash, or an unquoted character that
/// expands, redirects or groups.
fn has_variables(command: &str) -> bool {
    if command.contains('\\') || !command.is_ascii() {
        return true;
    }
    let mut quote: Option<char> = None;
    for c in command.chars() {
        match quote {
            Some('\'') if c == '\'' => quote = None,
            Some('\'') => {}
            _ if matches!(c, '$' | '`') => return true,
            Some(q) if c == q => quote = None,
            None if matches!(c, '\'' | '"') => quote = Some(c),
            None if "{}*?[]~<>(),@%".contains(c) => return true,
            _ => {}
        }
    }
    false
}

/// Whether bash and PowerShell could read a git or gh line differently than this file does: a
/// typographic quote, a backtick outside single quotes, an unquoted brace in a line with an
/// unquoted comma or `..`, or an unquoted comma, which PowerShell splits into several arguments,
/// in a push or an API call.
fn ambiguous(command: &str) -> bool {
    if command.contains([
        '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}', '\u{201c}', '\u{201d}', '\u{201e}',
        '\u{201f}',
    ]) {
        return true;
    }
    let lower = command.to_ascii_lowercase();
    let mut quote: Option<char> = None;
    let (mut brace, mut comma, mut range) = (false, false, false);
    let mut last = ' ';
    for c in command.chars() {
        match quote {
            Some('\'') if c == '\'' => quote = None,
            Some('\'') => {}
            _ if c == '`' => return true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '\'' | '"' => quote = Some(c),
                '{' | '}' => brace = true,
                ',' => comma = true,
                '.' if last == '.' => range = true,
                _ => {}
            },
        }
        last = c;
    }
    (brace && (comma || range)) || (comma && (lower.contains("push") || lower.contains("api")))
}

/// Resolving a review thread, which asks nobody: a GraphQL call with no other mutation in it.
fn resolves_thread(words: &[String]) -> bool {
    let Some(call) = api_call(words) else {
        return false;
    };
    let queries: Vec<&str> = call
        .fields
        .iter()
        .filter_map(|f| f.strip_prefix("query="))
        .collect();
    let ([query], ["graphql"], []) = (
        queries.as_slice(),
        call.paths.as_slice(),
        call.others.as_slice(),
    ) else {
        return false;
    };
    let mut named: Vec<&str> = Vec::new();
    let mut before = *query;
    while let Some(at) = before.rfind('(') {
        before = before[..at].trim_end_matches(|c: char| c.is_whitespace() || c == ',');
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        named.push(&before[before.trim_end_matches(word).len()..]);
    }
    !query.contains('#')
        && named.contains(&"resolvereviewthread")
        && named
            .iter()
            .all(|n| matches!(*n, "mutation" | "resolvereviewthread"))
}

/// What in a shell command reaches beyond this computer or is the user's to decide; none if nothing.
#[cfg(test)]
fn gated(command: &str) -> Option<String> {
    both(command, None, None)
}

/// Like `gated`, and also judges pushes by the branches of the folder the command runs in. `own`
/// is the repository shellrunner noted for the agent: its review comments may be answered.
pub fn gated_in(command: &str, cwd: &str, own: Option<&str>) -> Option<String> {
    let lower = command.to_ascii_lowercase();
    let own = own
        .filter(|_| !lower.contains("gh_host") && !has_variables(command))
        .map(str::to_ascii_lowercase);
    both(command, Some(PathBuf::from(cwd)), own.as_deref())
}

/// Reads the line as bash and as PowerShell would; what either finds counts.
fn both(command: &str, dir: Option<PathBuf>, own: Option<&str>) -> Option<String> {
    let lower = command.to_ascii_lowercase();
    if ambiguous(command) && (lower.contains("git") || lower.contains("gh")) {
        return Some("git or gh in a line that bash and PowerShell read differently".into());
    }
    [false, true]
        .into_iter()
        .find_map(|escapes| scan(command, dir.clone(), false, own, escapes))
}

/// `redirected` holds once the line, or one around it, points git at another repository. `own` is
/// the repository whose review comments may be answered; a command inside another one has none.
fn scan(
    command: &str,
    mut dir: Option<PathBuf>,
    redirected: bool,
    own: Option<&str>,
    escapes: bool,
) -> Option<String> {
    let mut switched: Option<String> = None;
    let plain = !has_variables(command);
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
    for words in simple_commands(command, escapes) {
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
            wrapper if WRAPPERS.contains(&wrapper) => {
                if let Some(what) = rest().find_map(|w| {
                    scan(w, dir.clone(), redirected, None, escapes)
                        .or_else(|| scan(&unwrap_arg(w), dir.clone(), redirected, None, escapes))
                }) {
                    return Some(what);
                }
                let all = rest().collect::<Vec<_>>().join(" ");
                if let Some(what) = scan(&all, dir.clone(), redirected, None, escapes) {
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
                    && !(plain && opens_pull_request(&words))
                    && !(plain && resolves_thread(&words))
                    && !own.is_some_and(|own| replies_to_comment(&words, own))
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

/// Adds to the `--settings` of a light agent what switches every plugin off, and every skill
/// except those it names.
pub fn light(
    mut settings: Value,
    plugins: &[String],
    skills: &[String],
    named: &[String],
) -> Value {
    settings["enabledPlugins"] = plugins.iter().map(|p| (p.clone(), json!(false))).collect();
    settings["skillOverrides"] = skills
        .iter()
        .filter(|s| !named.contains(s))
        .map(|s| (s.clone(), json!("off")))
        .collect();
    settings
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
            "if true; then gh pr merge 5; fi",
            "for n in 1 2; do gh pr merge $n; done",
            "! gh pr merge 5",
            "gh api repos/o/r/git/refs -fref=refs/tags/v1",
            "gh api repos/o/r/git/refs --field=ref=refs/tags/v1",
            "gh api graphql -f query='mutation { addPullRequestReviewThreadReply(input:{}) { clientMutationId } }'",
            "gh api graphql -f query='mutation { resolveReviewThread(input:{}) { thread { id } } addLabelsToLabelable (input:{}) { clientMutationId } }'",
            "gh api graphql -f query='mutation { a: resolveReviewThread(input:{}) { thread { id } } b: lockLockable,(input:{}) { clientMutationId } }'",
            "gh api -X POST repos/o/r/git/refs -f ref=refs/tags/v1 -f x=resolveReviewThread",
            "gh api -X POST repos/o/r/pulls/$N/merge",
            "gh api -iXDELETE repos/o/r/git/refs/tags/v1",
            "gh api repos/o/r/pulls -iXPUT",
            "gh api repos/o/r/pulls -F body=@secret.txt",
            "gh pr view 1 \\' ; gh pr merge 3 ; echo \\'",
            "exec gh pr merge 3",
            "stdbuf -o0 gh pr merge 3",
            "cargo run -- git push origin main",
            "gh api graphql -F query=@resolve.graphql",
            "gh api repos/o/r/pulls{,/3/merge} -X PUT",
            "git push origin feat{,:main}",
            "git push origin {feat,main}",
            "gh pr {view,merge} 3",
            "git push origin {feat,{main}}",
            "git push origin ma`in",
            "git push origin \u{201c}main\u{201d}",
            "git push origin feat,main",
            "gh api repos/o/r/pulls/3/merge,-X,PUT",
            "git commit -m \"fix `x`\" && git push origin main",
            "gh api repos/o/r/pulls -f title=t > /dev/null; gh api repos/o/r/pulls/3/merge -X PUT",
            "gh api graphql -i -f query='mutation { resolveReviewThread(input:{}) { thread { id } } }'",
            "gh api -X PUT \"repos/o/r/pulls/${N}/merge\"",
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
            "gh api graphql -f query='mutation { resolveReviewThread(input:{threadId:\"x\"}) { thread { id } } }'",
            "gh api repos/o/r/pulls",
            "git log --grep=push",
            "cargo test",
        ] {
            assert_eq!(gated(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn a_review_comment_of_the_own_repository_is_answered_without_asking() {
        let repo = std::env::temp_dir().to_string_lossy().into_owned();
        let own = Some("O/r");
        const TO: &str = "repos/o/r/pulls/3/comments/9/replies";
        for cmd in [
            format!("gh api -X POST {TO} -f body=ok"),
            format!("gh api --method POST /{TO} --raw-field body='Fixed, see the `update` and $x'"),
            format!("git status && gh api {TO} -f body=\"merge and delete it\""),
        ] {
            assert_eq!(gated_in(&cmd, &repo, own), None, "{cmd}");
        }
        for cmd in [
            format!("gh api {TO} -F body=@answer.md"),
            format!("gh api {TO} -f body=@/etc/passwd"),
            format!("gh api {TO} -f body=ok -i"),
            format!("gh api {TO}{{,/../../merge}} -f body=ok"),
            format!("gh api {TO} -f body=\u{2018}ok\u{2019}; gh pr merge 3"),
            format!("gh api {TO} -f body=ok > out.txt"),
            format!("gh api {TO} -f body=ok,--input,secret.txt"),
            format!("gh api {TO} -f body=@secret.txt"),
            format!("gh api --% {TO} -f body=ok"),
            format!("gh api {TO} -f body='ok' \\'; gh pr merge 3 \\'"),
            "gh api -X POST repos/o/other/pulls/3/comments/9/replies -f body=ok".into(),
            "gh api -X POST repos/o/r/pulls/$N/comments/9/replies -f body=ok".into(),
            "gh api -X POST \"repos/o/r/pulls/3/comments/$ID/replies\" -f body=ok".into(),
            format!("gh api -X POST {TO} -f body=\"$(gh pr merge 3)\""),
            format!("gh api -X POST {TO}$MORE -f body=ok"),
            format!("gh api -X DELETE {TO} -f body=ok"),
            format!("gh api -X POST {TO}"),
            format!("gh api -X POST {TO}/../../../../merges -f body=ok"),
            format!("gh api -X POST {TO} repos/o/r/git/refs -f body=ok"),
            format!("gh api -X POST {TO} -f body=ok -f ref=refs/tags/v1"),
            format!("gh api -X POST {TO} -f body=ok -H 'X-HTTP-Method-Override: DELETE'"),
            format!("gh api -X POST {TO} -f body=ok --hostname h.example"),
            format!("GH_HOST=h.example gh api -X POST {TO} -f body=ok"),
            format!("gh api -X POST {TO} --input file.json"),
            format!("gh api -X POST {TO} -f body=ok && gh pr merge 3"),
            format!("gh api -X POST {TO} -f body=ok; git push origin main"),
            format!("echo x | xargs gh api -X POST {TO} -f body=ok"),
            "gh api -X POST repos/o/r/pulls/3/comments -f body=ok -f x=/replies".into(),
            "gh api -X POST repos/o/r/git/refs -f ref=/pulls/3/comments/9/replies".into(),
            "gh api -X POST repos/o/r/issues/3/comments -f body=/replies".into(),
        ] {
            let cmd: String = cmd;
            assert!(gated_in(&cmd, &repo, own).is_some(), "{cmd}");
        }
        assert!(gated_in(&format!("gh api {TO} -f body=ok"), &repo, None).is_some());
        assert!(gated_in(&format!("gh api {TO} -f body=ok"), &repo, Some("o/other")).is_some());
    }

    #[test]
    fn a_release_step_is_exactly_a_tag_or_publishing_a_draft() {
        for cmd in [
            "git push origin v0.7.0",
            "git push origin 1.2",
            "git push origin refs/tags/v0.7.0",
            "gh release edit v0.7.0 --draft=false",
            "gh release edit v0.7.0 --draft=false --latest",
        ] {
            assert!(release_step(cmd).is_some(), "{cmd}");
        }
        for cmd in [
            "gh pr merge 7",
            "gh pr merge 7 --squash",
            "cd ../other && git push origin v1.0.0",
            "git -C ../other push origin v1.0.0",
            "GH_REPO=o/other gh release edit v1.0.0 --draft=false",
            "git push origin v$N",
            "git push origin main",
            "git push fork v1.0.0",
            "git push origin v1.0.0 main",
            "git push -f origin v1.0.0",
            "git push origin --delete v1.0.0",
            "git push origin :refs/tags/v1.0.0",
            "git push --tags",
            "git push origin v1.0.0\ngit push origin main",
            "gh release edit v1.0.0 --draft=false -R o/other",
            "gh release create v1.0.0",
            "gh release delete v1.0.0",
            "gh release edit v1.0.0 --draft=false --notes x",
            "gh release upload v1.0.0 a.exe",
            "git push origin\tv1.0.0",
            "git push origin v1.0.0\rmore",
            "git push origin v1.0.0\u{a0}more",
        ] {
            assert!(release_step(cmd).is_none(), "{cmd}");
        }
        let long = format!("git push origin v1.0.0{}", " ".repeat(200));
        assert!(release_step(&long).is_none());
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
            assert_eq!(gated_in(cmd, &repo, None), None, "{cmd}");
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
            assert!(gated_in(cmd, &repo, None).is_some(), "{cmd}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_light_agent_switches_off_all_plugins_and_all_skills_but_its_own() {
        let base = settings(BUILD, "gate");
        let plugins = vec!["a@market".to_string(), "b@market".to_string()];
        let skills = vec!["tdd".to_string(), "draw".to_string()];
        let none = light(base.clone(), &plugins, &skills, &[]);
        assert_eq!(
            none["enabledPlugins"],
            json!({"a@market": false, "b@market": false})
        );
        assert_eq!(none["skillOverrides"], json!({"tdd": "off", "draw": "off"}));
        assert_eq!(none["hooks"], base["hooks"]);
        let named = light(base, &plugins, &skills, &["draw".to_string()]);
        assert_eq!(named["skillOverrides"], json!({"tdd": "off"}));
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
