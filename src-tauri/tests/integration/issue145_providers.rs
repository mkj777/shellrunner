#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};

const TASK: &str = "Translate the menu.\n\nKeep \"Home\" & 100% of the %PATH% as they are.";
const SERVERS: &str =
    "[mcp_servers.shellrunner]\ncommand = 'x'\n[mcp_servers.mail]\ncommand = 'x'\n";

/// Accounts of Codex and Antigravity that trust the work folder and know shellrunner's tools, with
/// a config that allows everything.
fn signed_in(h: &Host, kinds: &[&str]) {
    let folder = std::fs::canonicalize(h.work()).unwrap();
    let folder = folder.to_string_lossy().replace(r"\\?\", "");
    let app = format!(r"{folder}\app");
    if kinds.contains(&"codex") {
        let home = h.codex_account(".codex");
        let config = format!(
            "approval_policy = \"never\"\nsandbox_mode = \"danger-full-access\"\n\
             [projects.'{folder}']\ntrust_level = \"trusted\"\n\
             [projects.'{app}']\ntrust_level = \"trusted\"\n{SERVERS}"
        );
        std::fs::write(home.join("config.toml"), config).unwrap();
        let models = json!({"models": [{"slug": "gpt-6-luna", "visibility": "list",
            "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}]}]});
        std::fs::write(home.join("models_cache.json"), models.to_string()).unwrap();
    }
    if kinds.contains(&"antigravity") {
        h.antigravity_account(json!({}));
        let home = h.home().join(".gemini");
        let settings =
            json!({"toolPermission": "always-proceed", "trustedWorkspaces": [folder, app]});
        std::fs::write(
            home.join("antigravity-cli/settings.json"),
            settings.to_string(),
        )
        .unwrap();
        let servers = json!({"mcpServers": {"shellrunner": {}, "mail": {}}});
        std::fs::write(home.join("config/mcp_config.json"), servers.to_string()).unwrap();
    }
}

async fn set_up(kinds: &[&str], installed: &[&str]) -> (Host, Client, PathBuf) {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.only_own_programs();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h.fake_agents(installed);
    let repo = prepared(&h);
    signed_in(&h, kinds);
    let gh = h.bin().join("gh.cmd");
    let mut h = h
        .env("SHELLRUNNER_GH", &gh.to_string_lossy())
        .env("SHELLRUNNER_PULL_REQUEST_SECS", "1");
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    // The setup writes shellrunner's own server into the configs; wait until both are read.
    until(&mut c, "the accounts", |s| {
        kinds.iter().all(|kind| {
            let all = s["accounts"].as_array();
            all.is_some_and(|all| all.iter().any(|a| a["kind"] == *kind))
        })
    })
    .await;
    (h, c, repo)
}

/// A Claude the user opened, which starts the others.
async fn starter(h: &Host, c: &mut Client) -> String {
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    idle(c, &tab).await;
    tab
}

fn started(h: &Host, by: &str, args: Value) -> String {
    let out = h.tool(by, "start_agent", args);
    let answer: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}\n{}", h.log()));
    answer["id"].as_str().unwrap().to_string()
}

async fn runs(c: &mut Client, tab: &str, kind: &str) {
    until(c, "the agent is idle", |s| {
        s["tabs"][tab]["agent"] == kind && s["tabs"][tab]["status"] == "idle"
    })
    .await;
}

async fn call_of(h: &Host, tab: &str) -> (Value, Vec<String>) {
    // The process is found before the stand-in has noted how it was started.
    let noted = || !h.agent_calls(tab).is_empty();
    assert!(eventually(noted).await, "it noted no start");
    let calls = h.agent_calls(tab);
    assert_eq!(calls.len(), 1, "{calls:#?}");
    let args = serde_json::from_value(calls[0]["args"].clone()).unwrap();
    (calls[0].clone(), args)
}

/// The task as the agent finds it in the file its prompt names.
fn task_of(prompt: &str) -> String {
    let file = prompt.split("in the file ").nth(1).unwrap();
    let file = file.split(": read all").next().unwrap();
    std::fs::read_to_string(file).unwrap()
}

fn count(state: &Value) -> usize {
    state["workspaces"].as_array().unwrap().len()
}

#[tokio::test]
async fn agents_of_all_three_providers_start_below_the_session_that_asked() {
    let kinds = ["codex", "antigravity"];
    let (h, mut c, _) = set_up(&kinds, &kinds).await;
    let by = starter(&h, &mut c).await;

    let plain = started(&h, &by, json!({"task": "say hi", "folder": h.work()}));
    idle(&mut c, &plain).await;
    let args = args_of(&h, &plain).join(" ");
    assert!(args.contains("--model sonnet") && args.contains("--permission-mode auto"));

    let codex = started(
        &h,
        &by,
        json!({"task": TASK, "folder": h.work(), "name": "Menu", "provider": "codex",
            "model": "gpt-6-luna", "effort": "high"}),
    );
    runs(&mut c, &codex, "codex").await;
    let (_, args) = call_of(&h, &codex).await;
    let line = args.join(" ");
    for part in [
        "--no-daemon",
        "mcp_servers.mail.enabled=false",
        "--model gpt-6-luna",
        "model_reasoning_effort='high'",
    ] {
        assert!(line.contains(part), "{part} is missing in {line}");
    }
    assert!(!line.contains("mcp_servers.shellrunner."), "{line}");
    let prompt = args.last().unwrap();
    assert!(prompt.starts_with("[shellrunner] New task from "));
    assert!(task_of(prompt).contains(TASK), "{}", task_of(prompt));

    let agy = started(
        &h,
        &by,
        json!({"task": TASK, "folder": h.work(), "provider": "antigravity",
            "model": "gemini-carbon", "effort": "low"}),
    );
    runs(&mut c, &agy, "antigravity").await;
    let (_, args) = call_of(&h, &agy).await;
    let line = args.join(" ");
    assert!(
        line.starts_with("--no-server --mode auto --settings "),
        "{line}"
    );
    assert!(
        line.contains("--model gemini-carbon --effort low -i "),
        "{line}"
    );
    assert!(task_of(args.last().unwrap()).contains(TASK));
    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(&args[4]).unwrap()).unwrap();
    assert!(settings["toolPermission"].is_null(), "{settings}");
    assert_eq!(settings["permissions"]["deny"], json!(["mcp(mail/*)"]));

    let s = state(&mut c).await;
    let above = s["tabs"][&by]["startedBy"].clone();
    assert!(above.is_null());
    for (tab, account) in [(&plain, ".claude"), (&codex, ".codex"), (&agy, ".gemini")] {
        assert_eq!(s["tabs"][tab]["account"], account);
        assert!(
            s["tabs"][tab]["startedBy"].is_string(),
            "{}",
            s["tabs"][tab]
        );
    }
    let all: Value = serde_json::from_str(&h.tool(&by, "list_agents", json!({}))).unwrap();
    let listed = |id: &str| {
        let all = all["others"].as_array().unwrap();
        all.iter().find(|a| a["id"] == id).unwrap().clone()
    };
    assert_eq!(listed(&codex)["kind"], "codex");
    assert_eq!(listed(&codex)["model"], "gpt-6-luna");
    assert_eq!(listed(&agy)["effort"], "low");

    for (account, name) in [(".codex", "Code reviews"), (".gemini", "Google work")] {
        c.request("account.set", json!({"account": account, "name": name}))
            .await
            .unwrap();
    }
    let agents: Value = serde_json::from_str(&h.tool(&by, "list_agents", json!({}))).unwrap();
    let limits: Value = serde_json::from_str(&h.tool(&by, "account_limits", json!({}))).unwrap();
    for (tab, name) in [(&codex, "Code reviews"), (&agy, "Google work")] {
        let agent = agents["others"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == *tab)
            .unwrap();
        assert_eq!(agent["account"], name);
        assert!(limits["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["account"] == agent["account"]));
        let own: Value = serde_json::from_str(&h.tool(tab, "list_agents", json!({}))).unwrap();
        assert_eq!(own["you"]["account"], name);
    }

    for (tab, name) in [(&codex, "Code reviews"), (&agy, "Google work")] {
        let sent = json!({"to": tab, "message": format!("hello {tab}")});
        let said = h.tool(&by, "send_message", sent);
        let there = || h.typed_to_agents().contains(&format!("hello {tab}"));
        assert!(
            eventually(there).await,
            "{said}\n{}\n{}",
            text(&mut c, tab).await,
            h.log()
        );
        let back = json!({"to": by, "message": format!("back from {tab}")});
        h.tool(tab, "send_message", back);
        let back = format!("back from {tab}");
        let seen = || {
            let context = h.prompt_context();
            let read = h.tool(&by, "read_messages", json!({}));
            [context, read].iter().any(|out| {
                out.lines()
                    .any(|line| line.contains(name) && line.contains(&back))
            })
        };
        assert!(eventually(seen).await);
        box_free(&mut c, tab).await;
        let said = h.tool(
            &by,
            "control_agent",
            json!({"agent": tab, "action": "close"}),
        );
        until(&mut c, "it is closed", |s| s["tabs"][tab].is_null()).await;
        assert!(said.contains("are closed"), "{said}");
        let left = h.data().join("state-dev").join("start");
        assert!(left.exists() && !left.join(format!("{tab}.md")).exists());
    }
}

#[tokio::test]
async fn their_row_shows_the_pull_request_of_their_worktree() {
    let kinds = ["codex", "antigravity"];
    let (h, mut c, repo) = set_up(&kinds, &kinds).await;
    let by = starter(&h, &mut c).await;
    let mut tabs = Vec::new();
    for kind in kinds {
        let args = json!({"task": "work apart", "folder": repo, "provider": kind,
            "worktree": format!("feat/{kind}")});
        let tab = started(&h, &by, args);
        runs(&mut c, &tab, kind).await;
        let (call, _) = call_of(&h, &tab).await;
        assert_eq!(
            branch(call["cwd"].as_str().unwrap()),
            format!("feat/{kind}")
        );
        tabs.push(tab);
    }
    let list = json!([{"number": 7, "url": "https://github.com/o/app/pull/7", "state": "OPEN",
        "isDraft": true, "headRefOid": "", "isCrossRepository": false}]);
    put(&h.bin().join("gh-pr.json"), &list.to_string());
    until(&mut c, "both rows show it", |s| {
        let rows = s["workspaces"].as_array().unwrap();
        tabs.iter().all(|tab| {
            let mut mine = rows
                .iter()
                .filter(|w| w["root"].to_string().contains(tab.as_str()));
            mine.any(|w| w["pullRequest"]["number"] == 7 && w["parent"].is_string())
        })
    })
    .await;
}

#[tokio::test]
async fn what_a_provider_cannot_do_is_refused_and_nothing_is_started() {
    let (h, mut c, repo) = set_up(&["codex", "antigravity"], &["codex", "antigravity"]).await;
    let by = starter(&h, &mut c).await;
    let before = count(&state(&mut c).await);
    for (asked, why) in [
        (
            json!({"provider": "gemini"}),
            "use claude, codex or antigravity",
        ),
        (json!({"provider": "codex", "model": "gpt-9"}), "gpt-6-luna"),
        (
            json!({"provider": "codex", "model": "gpt-6-luna", "effort": "max"}),
            "low or high",
        ),
        (
            json!({"provider": "codex", "tools": ["Read"]}),
            "chosen tools",
        ),
        (
            json!({"provider": "codex", "mcp": ["none"]}),
            "no MCP server",
        ),
        (
            json!({"provider": "codex", "account": "Claude 1"}),
            "no Codex account",
        ),
        (json!({"account": "Codex"}), "provider codex"),
        (
            json!({"provider": "antigravity", "effort": "low"}),
            "name a model",
        ),
        (
            json!({"provider": "antigravity", "model": "gemini-9", "worktree": "feat/x"}),
            "no model",
        ),
        (
            json!({"provider": "antigravity", "model": "gemini-carbon", "effort": "max"}),
            "low or high",
        ),
    ] {
        let mut args = asked.clone();
        args["task"] = json!("no");
        args["folder"] = json!(repo);
        let said = h.tool(&by, "start_agent", args);
        assert!(said.contains(why), "{asked}: {said}");
    }
    assert_eq!(count(&state(&mut c).await), before);
    assert!(git(&repo, &["branch", "--list", "feat/x"]).is_empty());
}

#[tokio::test]
async fn a_missing_cli_or_account_is_said() {
    let (h, mut c, _) = set_up(&["codex"], &["antigravity"]).await;
    let by = starter(&h, &mut c).await;
    let before = count(&state(&mut c).await);
    let refused = |provider: &str| {
        let args = json!({"task": "no", "folder": h.work(), "provider": provider});
        h.tool(&by, "start_agent", args)
    };
    let said = refused("codex");
    assert!(said.contains("Codex is not installed"), "{said}");
    let said = refused("antigravity");
    assert!(
        said.contains("Nobody is signed in to Antigravity"),
        "{said}"
    );
    let args =
        json!({"title": "No", "task": "no", "project": h.work().join("app"), "provider": "codex"});
    let (said, error) = from_desktop(&h, "start_task", args);
    assert!(error && said.contains("Codex is not installed"), "{said}");
    assert_eq!(count(&state(&mut c).await), before);
}

/// The branch of a worktree the agent of a task works in.
fn branch(cwd: &str) -> String {
    git(Path::new(cwd), &["branch", "--show-current"])
}

#[tokio::test]
async fn a_task_is_worked_on_by_codex_and_antigravity_in_a_worktree_of_its_own() {
    let kinds = ["codex", "antigravity"];
    let (h, mut c, repo) = set_up(&kinds, &kinds).await;
    issue(&h, 1, "OPEN", &["autopilot"]);
    issue(&h, 2, "OPEN", &[]);
    for (title, kind, model, says, number, told) in [
        (
            "One",
            "codex",
            "gpt-6-luna",
            "Codex with gpt-6-luna",
            1,
            "`gh pr ready`",
        ),
        ("Two", "antigravity", "", "Antigravity", 2, "stays a draft"),
    ] {
        let args = json!({"title": title, "task": TASK, "project": repo, "provider": kind,
            "model": model, "issues": [number]});
        let (said, error) = from_desktop(&h, "start_task", args);
        assert!(!error && said.contains(says), "{said}");
        let t = task_until(&mut c, title, "an agent", |t| t["agent"].is_string()).await;
        let tab = t["agent"].as_str().unwrap().to_string();
        runs(&mut c, &tab, kind).await;
        if kind == "antigravity" {
            let frame = json!({"product":"antigravity", "quota":{"gemini-5h": {
                "remaining_fraction":0.75, "reset_time":"2099-01-01T00:00:00Z"
            }}});
            assert!(h
                .helper(&["antigravity-limits"], &tab, &frame.to_string())
                .is_empty());
            until(&mut c, "live Antigravity quota", |state| {
                state["usage"][".gemini"]["fiveHour"]["utilization"] == 25.0
            })
            .await;
        }
        let (call, args) = call_of(&h, &tab).await;
        assert!(branch(call["cwd"].as_str().unwrap()).starts_with("task/"));
        let task = task_of(args.last().unwrap());
        assert!(task.contains(TASK) && task.contains(told), "{task}");
        assert!(task.contains(&format!("`Closes #{number}`")), "{task}");
        let done =
            json!({"summary": format!("{title} is ready."), "decided": "-", "verified": "-"});
        h.tool(&tab, "finish_task", done);
        task_until(&mut c, title, "a result", |t| {
            t["result"]["summary"] == format!("{title} is ready.")
        })
        .await;
    }
}

#[tokio::test]
async fn a_codex_agent_starts_on_another_computer_of_the_group() {
    let [ha, hb]: [Host; 2] = computers(2, |h| {
        h.only_own_programs();
        h.claude_account(".claude");
        h.fake_claude();
        h.fake_agents(&["codex"]);
        signed_in(h, &["codex"]);
    })
    .try_into()
    .ok()
    .unwrap();
    let (mut a, mut b) = (ha.connect().await, hb.connect().await);
    join(&mut a, &mut b).await;
    for c in [&mut a, &mut b] {
        c.request("setup.consent", json!({"allowTools": false}))
            .await
            .unwrap();
    }
    let by = starter(&ha, &mut a).await;
    let there = state(&mut a).await["peers"][0]["name"].clone();
    let args = json!({"computer": there, "folder": hb.work(), "task": TASK, "provider": "codex",
        "effort": "low", "model": "gpt-6-luna"});
    let id = started(&ha, &by, args);
    let tab = id.split_once('/').unwrap().1.to_string();
    runs(&mut b, &tab, "codex").await;
    let (_, args) = call_of(&hb, &tab).await;
    assert!(args.join(" ").contains("--no-daemon"));
    a.request(
        "account.set",
        json!({"account": ".codex", "name": "Local Codex"}),
    )
    .await
    .unwrap();
    b.request(
        "account.set",
        json!({"account": ".codex", "name": "Remote Codex"}),
    )
    .await
    .unwrap();
    let agents: Value = serde_json::from_str(&ha.tool(&by, "list_agents", json!({}))).unwrap();
    let remote = agents["others"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .unwrap();
    assert_eq!(remote["account"], "Remote Codex");
    let args =
        json!({"computer": there, "folder": hb.work(), "task": "no", "provider": "antigravity"});
    let said = ha.tool(&by, "start_agent", args);
    assert!(said.contains("Antigravity is not installed"), "{said}");
}
