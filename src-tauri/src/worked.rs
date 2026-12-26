//! What an agent pushed and which pull requests it opened, read from the lines of its session.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// How many branches and pull requests of one agent are kept.
const KEPT: usize = 5;

/// What a pull request is found by.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Head {
    Branch(String),
    Number(u64),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Work {
    /// `owner/repo` on GitHub.
    pub project: String,
    pub head: Head,
    /// When it was pushed or opened, in seconds.
    pub at: f64,
}

/// A call whose outcome is not read yet.
#[derive(Clone, Debug, Default)]
struct Call {
    id: String,
    command: String,
    folder: String,
    at: f64,
    /// It opens a pull request without a shell.
    opens: bool,
}

/// How far the session of an agent is read, and what it worked on, the latest last.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Session {
    pub kind: String,
    pub path: String,
    read: u64,
    pub work: Vec<Work>,
    #[serde(skip)]
    open: Vec<Call>,
}

impl Session {
    /// Turns to the session an agent of `kind` has now. A new conversation of the same kind starts
    /// empty; one that took over from another kind goes on with the same work.
    pub fn follow(&mut self, kind: &str, path: &str) {
        if self.path != path {
            let name = |p: &str| Path::new(p).file_name().map(|n| n.to_os_string());
            if self.kind == kind && !self.path.is_empty() && name(&self.path) != name(path) {
                self.work.clear();
            }
            self.path = path.into();
            self.read = 0;
            self.open.clear();
        }
        self.kind = kind.into();
    }

    /// Reads the lines written since the last time.
    pub fn read_on(&mut self) {
        use std::io::{BufRead, Seek, SeekFrom};
        let Ok(mut file) = std::fs::File::open(&self.path) else {
            return;
        };
        if file.metadata().is_ok_and(|m| m.len() < self.read) {
            self.read = 0;
        }
        if file.seek(SeekFrom::Start(self.read)).is_err() {
            return;
        }
        let mut lines = std::io::BufReader::new(file);
        let mut line = Vec::new();
        while lines.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            if line.last() != Some(&b'\n') {
                break;
            }
            self.read += line.len() as u64;
            self.line(&String::from_utf8_lossy(&line));
            line.clear();
        }
    }

    fn line(&mut self, line: &str) {
        let named = ["push", "pr create", "create_pull_request"];
        let wanted = named.iter().any(|w| line.contains(w))
            || self.open.iter().any(|c| line.contains(c.id.as_str()));
        if !wanted {
            return;
        }
        let Ok(e) = serde_json::from_str::<Value>(line.trim_start_matches('\u{feff}')) else {
            return;
        };
        if e.get("payload").is_some() {
            self.codex(&e);
        } else if e.get("step_index").is_some() {
            self.antigravity(&e);
        } else {
            self.claude(&e);
        }
    }

    fn claude(&mut self, e: &Value) {
        for part in e["message"]["content"].as_array().into_iter().flatten() {
            match part["type"].as_str() {
                Some("tool_use") => self.begin(Call {
                    id: text(&part["id"]),
                    command: text(&part["input"]["command"]),
                    folder: text(&e["cwd"]),
                    at: time(&e["timestamp"]),
                    opens: opens(&part["name"]),
                }),
                Some("tool_result") => {
                    let ok = part["is_error"] != true;
                    self.end(&text(&part["tool_use_id"]), &said(&part["content"]), ok);
                }
                _ => {}
            }
        }
    }

    fn codex(&mut self, e: &Value) {
        let p = &e["payload"];
        let at = time(&e["timestamp"]);
        let last = |command: &Value| match command.as_array() {
            Some(parts) => parts.last().map(text).unwrap_or_default(),
            None => text(command),
        };
        match p["type"].as_str() {
            Some("item_completed") if p["item"]["type"] == "CommandExecution" => {
                let run = &p["item"];
                let folder = text(&run["cwd"]);
                let folder = folder.strip_prefix("file://").unwrap_or(&folder);
                let call = Call {
                    command: last(&run["command"]),
                    folder: folder.into(),
                    at,
                    ..Call::default()
                };
                self.done(
                    &call,
                    &text(&run["aggregated_output"]),
                    run["exit_code"] == 0,
                );
            }
            Some("function_call") => {
                let args: Value =
                    serde_json::from_str(p["arguments"].as_str().unwrap_or("")).unwrap_or_default();
                let command = [&args["cmd"], &args["command"]].map(last).concat();
                self.begin(Call {
                    id: text(&p["call_id"]),
                    command,
                    folder: text(&args["workdir"]),
                    at,
                    opens: opens(&p["name"]),
                });
            }
            Some("function_call_output") => {
                let output = said(&p["output"]);
                let ok = output.contains("code 0") || output.contains("code: 0");
                self.end(&text(&p["call_id"]), &output, ok);
            }
            _ => {}
        }
    }

    /// Antigravity names no ids: the outcomes of its commands follow in their order.
    fn antigravity(&mut self, e: &Value) {
        const ID: &str = "\"step_index\"";
        if e["type"] == "PLANNER_RESPONSE" {
            self.open.clear();
            for call in e["tool_calls"].as_array().into_iter().flatten() {
                // Each value is JSON of its own.
                let arg = |key: &str| {
                    let raw = text(&call["args"][key]);
                    serde_json::from_str::<String>(&raw).unwrap_or(raw)
                };
                if call["name"] == "run_command" {
                    self.open.push(Call {
                        id: ID.into(),
                        command: arg("CommandLine"),
                        folder: arg("Cwd"),
                        at: time(&e["created_at"]),
                        opens: false,
                    });
                }
            }
            return;
        }
        let said = text(&e["content"]);
        let behind = said.contains("Task Description:");
        if behind || said.contains("Command exited") || said.contains("Command output:") {
            let output = if behind { "" } else { said.as_str() };
            self.end(ID, output, behind || said.contains("code 0"));
        }
    }

    fn begin(&mut self, call: Call) {
        if !call.id.is_empty() && (call.opens || !steps(&call).is_empty()) {
            self.open.push(call);
        }
    }

    fn end(&mut self, id: &str, output: &str, ok: bool) {
        if let Some(at) = self.open.iter().position(|c| c.id == id) {
            let call = self.open.remove(at);
            self.done(&call, output, ok);
        }
    }

    fn done(&mut self, call: &Call, output: &str, ok: bool) {
        let steps = steps(call);
        let pushes: Vec<(&String, &Option<String>)> = steps
            .iter()
            .filter_map(|s| match s {
                Step::Push { folder, branch } => Some((folder, branch)),
                Step::Open => None,
            })
            .collect();
        if let Some((folder, _)) = pushes.first() {
            let named = pushed(output);
            let silent = ["up-to-date", "up to date", "fatal:", "error:", "rejected"];
            if named.is_empty() && ok && !silent.iter().any(|s| output.contains(s)) {
                for &(folder, branch) in &pushes {
                    let branch = branch.clone().or_else(|| branch_of(folder));
                    self.add(project_of(folder), branch.map(Head::Branch), call.at);
                }
            }
            for (project, branch) in named {
                let project = project.or_else(|| project_of(folder));
                self.add(project, Some(Head::Branch(branch)), call.at);
            }
        }
        let opened = match call.opens {
            true => output
                .find("github.com/")
                .and_then(|at| pull_request(&output[at..])),
            false => steps
                .contains(&Step::Open)
                .then(|| {
                    let mut lines = output.lines().map(str::trim);
                    lines.find_map(|l| pull_request(l.strip_prefix("https://")?))
                })
                .flatten(),
        };
        if let Some((project, number)) = opened {
            self.add(Some(project), Some(Head::Number(number)), call.at);
        }
    }

    fn add(&mut self, project: Option<String>, head: Option<Head>, at: f64) {
        let (Some(project), Some(head)) = (project, head) else {
            return;
        };
        self.work.retain(|w| w.project != project || w.head != head);
        self.work.push(Work { project, head, at });
        if self.work.len() > KEPT {
            self.work.remove(0);
        }
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// The text of an outcome, which is a string or a list of parts.
fn said(v: &Value) -> String {
    match v.as_array() {
        Some(parts) => {
            let parts: Vec<String> = parts.iter().map(|p| text(&p["text"])).collect();
            parts.join("\n")
        }
        None if v.is_object() => said(&v["output"]),
        None => text(v),
    }
}

fn time(v: &Value) -> f64 {
    v.as_str().and_then(crate::limits::unix_time).unwrap_or(0.0)
}

fn opens(tool: &Value) -> bool {
    tool.as_str()
        .is_some_and(|name| name.ends_with("create_pull_request"))
}

/// `owner/repo` of the repository `folder` is in. Reads the disk.
pub fn project_of(folder: &str) -> Option<String> {
    crate::repo::project(Path::new(folder))?.1
}

/// The branch checked out at `folder` or above it.
pub fn branch_of(folder: &str) -> Option<String> {
    let mut up = Path::new(folder).ancestors();
    let top = up.find(|dir| dir.join(".git").exists())?;
    crate::worktree::current_branch(&top.to_string_lossy())
}

#[derive(Debug, PartialEq)]
enum Step {
    Push {
        folder: String,
        /// The branch it names; without one it is the one checked out.
        branch: Option<String>,
    },
    Open,
}

/// `path` as this system writes it: Git Bash and Codex write `/c/…` and `/C:/…`.
fn native(path: &str) -> String {
    let rest = path.strip_prefix('/').filter(|_| cfg!(windows));
    match rest.map(|r| (r, r.as_bytes())) {
        Some((r, [_, b':', ..])) => r.into(),
        Some((r, [drive, b'/', ..])) if drive.is_ascii_alphabetic() => {
            format!("{}:{}", *drive as char, &r[1..])
        }
        _ => path.into(),
    }
}

fn joined(folder: &str, to: &str) -> String {
    let to = native(to.trim_matches(['"', '\'']));
    Path::new(folder).join(to).to_string_lossy().into_owned()
}

/// The pushes and new pull requests in a command line.
fn steps(call: &Call) -> Vec<Step> {
    let mut folder = native(&call.folder);
    let mut out = Vec::new();
    for part in call.command.split(['\n', ';', '&', '|']) {
        let part = command(part.trim());
        let mut words = std::iter::successors(word(part), |(_, rest)| word(rest))
            .map(|(w, _)| w.trim_matches(['"', '\'', ')', '}']));
        let program = words.next().unwrap_or("").trim_end_matches(".exe");
        match program {
            "cd" | "Set-Location" | "pushd" => {
                if let Some((_, to)) = part.split_once(char::is_whitespace) {
                    folder = joined(&folder, to.trim());
                }
            }
            "gh" if words.next() == Some("pr") && words.next() == Some("create") => {
                out.push(Step::Open)
            }
            "git" => out.extend(push(&folder, words)),
            _ => {}
        }
    }
    out
}

/// The first word of `text` and what follows it. Spaces between quotes do not end a word.
fn word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let mut quote = None;
    let end = text.find(|c: char| {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        quote.is_none() && c.is_whitespace()
    });
    let end = end.unwrap_or(text.len());
    (!text.is_empty()).then(|| text.split_at(end))
}

/// `part` from the program on: without the brackets, shell keywords and assignments before it.
fn command(mut part: &str) -> &str {
    loop {
        part = part.trim_start_matches(['(', '{', '}', ' ', '\t']);
        part = part.strip_prefix("$(").unwrap_or(part);
        let Some((first, rest)) = word(part) else {
            return part;
        };
        let condition = first.starts_with("if(") || first == "if" && rest.trim().starts_with('(');
        let assigned = rest.trim_start().strip_prefix('=');
        part = if condition {
            part.split_once('{').map_or(rest, |(_, block)| block)
        } else if matches!(first, "if" | "elif" | "then" | "do" | "else" | "!") {
            rest
        } else if let Some(value) = assigned.filter(|_| first.starts_with('$')) {
            value
        } else if let Some((name, value)) = first.split_once('=') {
            if name.starts_with('-') {
                return part;
            }
            if value.trim_start_matches('"').starts_with("$(") {
                part[name.len() + 1..].trim_start_matches('"')
            } else if name.starts_with('$') {
                &part[name.len() + 1..]
            } else {
                rest
            }
        } else {
            return part;
        };
    }
}

fn push<'a>(folder: &str, mut words: impl Iterator<Item = &'a str>) -> Option<Step> {
    let mut folder = folder.to_string();
    loop {
        match words.next()? {
            "-C" => folder = joined(&folder, words.next()?),
            "-c" => drop(words.next()),
            "push" => break,
            flag if flag.starts_with('-') => {}
            _ => return None,
        }
    }
    let words: Vec<&str> = words.filter(|w| !w.contains('>')).collect();
    let nothing = ["--dry-run", "-n", "--delete", "-d", "--tags"];
    if words.iter().any(|w| nothing.contains(w)) {
        return None;
    }
    let refs = words.iter().filter(|w| !w.starts_with('-')).skip(1);
    let deletes = |r: &&&str| r.len() > 1 && r.starts_with(':');
    let named = refs.clone().find(|r| !deletes(r));
    if named.is_none() && refs.clone().next().is_some() {
        return None;
    }
    let branch = named.map(|r| r.rsplit(':').next().unwrap_or(r).trim_start_matches('+'));
    let branch = branch.map(|b| b.strip_prefix("refs/heads/").unwrap_or(b));
    let plain = |b: &&str| *b != "HEAD" && !b.is_empty() && !b.contains(['$', '%', '`']);
    Some(Step::Push {
        folder,
        branch: branch.filter(plain).map(str::to_owned),
    })
}

/// The branches git says it pushed, each with the project where it names it.
fn pushed(output: &str) -> Vec<(Option<String>, String)> {
    let mut project = None;
    let mut fetched = false;
    let mut out = Vec::new();
    for line in output.lines().map(str::trim) {
        if let Some(to) = line.strip_prefix("To ") {
            project = crate::repo::of_url(to.trim());
            fetched = false;
        } else if line.starts_with("From ") {
            fetched = true;
        }
        let Some((from, to)) = line.split_once(" -> ").filter(|_| !fetched) else {
            continue;
        };
        let new = from.starts_with("* [new branch]");
        let range = from
            .trim_start_matches(['+', ' '])
            .split_whitespace()
            .next();
        let moved = range.is_some_and(|r| {
            r.contains("..") && r.bytes().all(|b| b.is_ascii_hexdigit() || b == b'.')
        });
        let branch = to.split_whitespace().next().unwrap_or("");
        if (new || moved) && !branch.is_empty() {
            out.push((project.clone(), branch.to_string()));
        }
    }
    out
}

/// Project and number in `github.com/owner/repo/pull/7`.
fn pull_request(link: &str) -> Option<(String, u64)> {
    let mut parts = link.strip_prefix("github.com/")?.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    (parts.next()? == "pull").then_some(())?;
    let rest = parts.next()?;
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    Some((format!("{owner}/{repo}"), rest[..digits].parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const AT: &str = "2026-12-24T10:00:00Z";
    const PUSHED: &str = "remote: \nTo https://github.com/o/app.git\n * [new branch]      HEAD -> feat/x\nbranch 'feat/x' set up to track 'origin/feat/x'.\n";
    const OPENED: &str = "Creating draft pull request for feat/x into main in o/app\n\nhttps://github.com/o/app/pull/12\nhint: more\n";

    fn read(lines: &[Value]) -> Vec<(String, Head)> {
        let mut s = Session::default();
        lines.iter().for_each(|l| s.line(&l.to_string()));
        assert!(s.work.iter().all(|w| w.at > 0.0));
        s.work.into_iter().map(|w| (w.project, w.head)).collect()
    }

    fn branch(name: &str) -> (String, Head) {
        ("o/app".into(), Head::Branch(name.into()))
    }

    fn number(n: u64) -> (String, Head) {
        ("o/app".into(), Head::Number(n))
    }

    fn claude(command: &str, output: &str, error: bool) -> [Value; 2] {
        [
            json!({"type": "assistant", "timestamp": AT, "cwd": "/none", "message": {"content": [
                {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": command}}]}}),
            json!({"type": "user", "timestamp": AT, "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "is_error": error,
                 "content": [{"type": "text", "text": output}]}]}}),
        ]
    }

    #[test]
    fn a_claude_that_pushes_and_opens_works_on_it() {
        assert_eq!(
            read(&claude("git push -u origin HEAD", PUSHED, false)),
            [branch("feat/x")]
        );
        let both = claude(
            "cd app && git push && gh pr create --draft",
            &format!("{PUSHED}{OPENED}"),
            false,
        );
        assert_eq!(read(&both), [branch("feat/x"), number(12)]);
        let mut tool = claude(
            "",
            r#"{"url":"https://github.com/o/app/pull/9","body":"https://github.com/o/app/pull/3"}"#,
            false,
        );
        tool[0]["message"]["content"][0]["name"] = json!("mcp__github__create_pull_request");
        assert_eq!(read(&tool), [number(9)]);
    }

    #[test]
    fn a_codex_that_pushes_and_opens_works_on_it() {
        let ran = |command: &str, output: &str| {
            json!({"timestamp": AT, "type": "event_msg", "payload": {"type": "item_completed", "item": {
                "type": "CommandExecution", "command": ["pwsh.exe", "-Command", command],
                "cwd": "file:///C:/none", "aggregated_output": output, "exit_code": 0}}})
        };
        assert_eq!(
            read(&[ran("git push", PUSHED), ran("gh pr create --draft", OPENED)]),
            [branch("feat/x"), number(12)]
        );
        let called = [
            json!({"timestamp": AT, "type": "response_item", "payload": {"type": "function_call",
                "name": "exec_command", "call_id": "c1", "arguments": "{\"cmd\":\"git push\"}"}}),
            json!({"timestamp": AT, "type": "response_item", "payload": {"type": "function_call_output",
                "call_id": "c1", "output": format!("Process exited with code 0\n{PUSHED}")}}),
        ];
        assert_eq!(read(&called), [branch("feat/x")]);
    }

    #[test]
    fn an_antigravity_that_pushes_and_opens_works_on_it() {
        let run =
            |c: &str| json!({"name": "run_command", "args": {"CommandLine": json!(c).to_string()}});
        let out = |o: &str| {
            json!({"step_index": 2, "type": "GENERIC", "created_at": AT,
                "content": format!("Command exited with code 0.\n\nCommand output:\n{o}")})
        };
        let lines = [
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "created_at": AT,
                "tool_calls": [run("ls"), run("git push"), run("gh pr create")]}),
            out("a.txt"),
            json!({"step_index": 2, "type": "GENERIC", "created_at": AT, "content": "Created file."}),
            out(PUSHED),
            out(OPENED),
        ];
        assert_eq!(read(&lines), [branch("feat/x"), number(12)]);
    }

    #[test]
    fn talking_about_a_pull_request_is_no_work_on_it() {
        let link = "https://github.com/o/app/pull/12\n";
        for command in [
            "gh pr view 12",
            "gh pr merge 12",
            "gh pr ready 12",
            "gh pr comment 12 --body push",
            "gh pr list",
            "git fetch",
            "git push --dry-run",
            "git push origin --delete feat/x",
            "git push origin :feat/x",
            "git stash push",
            "grep -rn 'gh pr create' docs",
            "echo git push",
        ] {
            assert_eq!(
                read(&claude(command, &format!("{link}{PUSHED}"), false)),
                [],
                "{command}"
            );
        }
        let refused = "To https://github.com/o/app.git\n ! [rejected]        feat/x -> feat/x (fetch first)\nerror: failed to push some refs";
        assert_eq!(read(&claude("git push", refused, true)), []);
    }

    #[test]
    fn git_is_found_behind_keywords_assignments_and_quoted_paths() {
        for command in [
            "git commit -m x; if ($?) { git push }",
            "if git push; then echo ok; fi",
            "for r in a; do git push; done",
            "$out = git push",
            "$out=git push",
            "OUT=$(git push)",
            "OUT=\"$(git push)\"",
            "A=\"b c\" git push",
            "git -C \"C:/Users/Max M/app\" push",
        ] {
            assert_eq!(
                read(&claude(command, PUSHED, false)),
                [branch("feat/x")],
                "{command}"
            );
        }
        for command in [
            "if ($?) { gh pr create }",
            "then gh pr create",
            "$url = gh pr create",
            "URL=$(gh pr create)",
        ] {
            assert_eq!(
                read(&claude(command, OPENED, false)),
                [number(12)],
                "{command}"
            );
        }
    }

    #[test]
    fn what_a_pull_brought_is_not_what_was_pushed() {
        let output = "From https://github.com/o/app\n   1111111..2222222  main -> origin/main\n * [new branch]      other -> origin/other\nTo https://github.com/o/app.git\n + 3333333...4444444 feat/x -> feat/x (forced update)\n";
        assert_eq!(
            read(&claude("git pull; git push -f", output, false)),
            [branch("feat/x")]
        );
    }

    #[test]
    fn the_latest_work_is_last_and_only_some_is_kept() {
        let mut s = Session::default();
        for n in [1, 2, 3, 4, 5, 6, 3] {
            s.add(Some("o/app".into()), Some(Head::Number(n)), 1.0);
        }
        let numbers: Vec<Head> = s.work.into_iter().map(|w| w.head).collect();
        assert_eq!(numbers, [2, 4, 5, 6, 3].map(Head::Number));
    }

    #[test]
    fn a_push_that_says_nothing_counts_for_the_named_or_checked_out_branch() {
        let dir = std::env::temp_dir().join(format!("sr-worked-{}", crate::bus::unique()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/feat/here\n").unwrap();
        std::fs::write(
            dir.join(".git/config"),
            "[remote \"origin\"]\n\turl = https://github.com/o/app.git\n",
        )
        .unwrap();
        for (command, name) in [
            ("git push -q", "feat/here"),
            ("cd sub && git push -q 2>&1 | tail -1", "feat/here"),
            ("git push -q origin HEAD:feat/there", "feat/there"),
            ("git -c a.b=c push -q origin +feat/named", "feat/named"),
        ] {
            let mut lines = claude(command, "", false);
            lines[0]["cwd"] = json!(dir.to_string_lossy());
            assert_eq!(read(&lines), [branch(name)], "{command}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_session_is_read_on_and_a_new_one_starts_empty() {
        let file = |name: &str| {
            std::env::temp_dir().join(format!("sr-worked-{}-{name}.jsonl", crate::bus::unique()))
        };
        let (one, two) = (file("one"), file("two"));
        let [call, result] = claude("git push", PUSHED, false).map(|l| format!("{l}\n"));
        std::fs::write(&one, format!("{call}{}", &result[..20])).unwrap();
        std::fs::write(&two, "").unwrap();
        let path = |p: &Path| p.to_string_lossy().into_owned();
        let mut s = Session::default();
        s.follow("claude", &path(&one));
        s.read_on();
        assert!(s.work.is_empty(), "the outcome is only half written");
        std::fs::write(&one, format!("{call}{result}")).unwrap();
        s.read_on();
        assert_eq!(s.work.len(), 1);
        let mut other = s.clone();
        other.follow("codex", &path(&two));
        assert_eq!(other.work.len(), 1, "it took over");
        s.follow("claude", &path(&two));
        assert!(s.work.is_empty(), "a new conversation");
        let _ = (std::fs::remove_file(one), std::fs::remove_file(two));
    }
}
