#![cfg(windows)]

use crate::common;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};

/// A host with all three programs that trust nothing yet, and a repository with a worktree inside
/// a folder that is trusted.
async fn host() -> (Host, Client, PathBuf) {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.only_own_programs();
    h.claude_account(".claude2");
    h.fake_claude();
    h.fake_agents(&["codex", "antigravity"]);
    h.codex_account(".codex");
    h.antigravity_account(json!({}));
    let all = h.work().join("all");
    let shop = all.join("shöp");
    std::fs::create_dir_all(&shop).unwrap();
    let yes = json!({"hasTrustDialogAccepted": true});
    let config = json!({"projects": {key(&all): yes}}).to_string();
    std::fs::write(h.home().join(".claude2/.claude.json"), config).unwrap();
    let git = |args: &[&str]| {
        common::tasks::git(&shop, args);
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(shop.join("a.txt"), "a").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    let tree = all.join("tree");
    git(&["worktree", "add", "-q", tree.to_str().unwrap()]);
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    (h, c, all)
}

fn key(folder: &Path) -> String {
    let real = std::fs::canonicalize(folder).unwrap();
    let real = real.to_string_lossy().replace(r"\\?\", "");
    real.replace('\\', "/")
}

fn trusted(h: &Host) -> Vec<String> {
    let text = std::fs::read_to_string(h.home().join(".claude2/.claude.json")).unwrap();
    let config: Value = serde_json::from_str(&text).unwrap();
    let projects = config["projects"].as_object().unwrap();
    projects.keys().cloned().collect()
}

async fn typed(c: &mut Client, folder: &Path, line: &str) -> String {
    let made = c
        .request("workspace.create", json!({"cwd": folder}))
        .await
        .unwrap();
    let tab = made["tab"].as_str().unwrap().to_string();
    expect_text(c, &tab, "> ").await;
    type_line(c, &tab, line).await;
    tab
}

async fn args_of(h: &Host, tab: &str) -> Vec<String> {
    assert!(eventually(|| !h.agent_calls(tab).is_empty()).await);
    serde_json::from_value(h.agent_calls(tab)[0]["args"].clone()).unwrap()
}

#[tokio::test]
async fn a_program_the_user_types_trusts_exactly_its_folder() {
    let (h, mut c, all) = host().await;
    let (shop, tree) = (all.join("shöp"), all.join("tree"));
    let claude = "$env:CLAUDE_CONFIG_DIR = \"$env:SHELLRUNNER_HOME\\.claude2\"; claude";
    let tab = typed(&mut c, &tree, claude).await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    assert_eq!(trusted(&h), [key(&all), key(&shop)]);

    let before = std::fs::read_to_string(h.home().join(".codex/config.toml")).unwrap();
    let tab = typed(&mut c, &shop, "codex resume 'it is' --last").await;
    let args = args_of(&h, &tab).await;
    assert_eq!(args[0], "-c", "{args:?}");
    let shown = key(&shop).replace('/', "\\");
    assert!(args[1].starts_with("projects={'"), "{args:?}");
    assert!(
        args[1].contains(&format!("'{shown}'={{trust_level='trusted'}}")),
        "{args:?}"
    );
    assert!(
        !args[1].contains(&format!("'{}'", key(&all).replace('/', "\\"))),
        "{args:?}"
    );
    assert_eq!(args[2..], ["resume", "it is", "--last"], "{args:?}");
    let after = std::fs::read_to_string(h.home().join(".codex/config.toml")).unwrap();
    assert_eq!(before, after);
    let tab = typed(&mut c, &shop, "codex exec hello").await;
    assert_eq!(args_of(&h, &tab).await, ["exec", "hello"]);

    let tab = typed(&mut c, &tree, "agy --mode plan").await;
    let args = args_of(&h, &tab).await;
    assert_eq!(args[0], "--settings", "{args:?}");
    assert_eq!(args[2..], ["--mode", "plan"], "{args:?}");
    let file = PathBuf::from(&args[1]);
    let session: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let list = session["trustedWorkspaces"].to_string();
    assert!(list.contains("tree") && !list.contains("shöp"), "{list}");
    c.request("tab.close", json!({"tab": tab})).await.unwrap();
    assert!(eventually(|| !file.exists()).await);
}

#[tokio::test]
async fn an_agent_of_an_agent_trusts_exactly_its_folder() {
    let (h, mut c, all) = host().await;
    let (shop, tree) = (all.join("shöp"), all.join("tree"));
    let (_, me) = workspace(&h, &mut c).await;
    let start = |provider: &str, worktree: Option<&str>| {
        let args = json!({"task": "x", "folder": shop, "provider": provider, "worktree": worktree});
        let out = h.tool(&me, "start_agent", args);
        let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
        assert!(!out.contains("trust"), "{out}");
        let folder = new["worktree"].as_str().map_or(shop.clone(), PathBuf::from);
        (new["id"].as_str().unwrap().to_string(), folder)
    };
    start("claude", None);
    start("claude", Some("feat/one"));
    assert_eq!(trusted(&h), [key(&all), key(&shop)]);
    for worktree in [None, Some("feat/two")] {
        let (tab, folder) = start("codex", worktree);
        let args = args_of(&h, &tab).await;
        let trust = args.iter().find(|a| a.starts_with("projects=")).unwrap();
        let shown = key(&folder).replace('/', "\\");
        assert!(trust.contains(&format!("'{shown}'")), "{trust}");
        assert_eq!(
            args.iter().filter(|a| a.starts_with("projects=")).count(),
            1
        );
    }
    let (tab, folder) = start("antigravity", Some("feat/three"));
    let args = args_of(&h, &tab).await;
    let at = args.iter().position(|a| a == "--settings").unwrap();
    let session = std::fs::read_to_string(&args[at + 1]).unwrap();
    let session: Value = serde_json::from_str(&session).unwrap();
    let shown = json!(key(&folder).replace('/', "\\"));
    let list = session["trustedWorkspaces"].as_array().unwrap();
    assert!(list.contains(&shown), "{list:?}");
    assert!(
        !list.contains(&json!(key(&tree).replace('/', "\\"))),
        "{list:?}"
    );
    assert!(tree.is_dir());
}

#[tokio::test]
async fn an_agent_keeps_the_trust_after_a_restart_and_on_other_accounts() {
    let (mut h, c, all) = host().await;
    drop(c);
    h.reboot();
    h.claude_account(".claude3");
    h.run();
    let mut c = h.connect().await;
    let shop = all.join("shöp");
    let (_, me) = workspace(&h, &mut c).await;
    let out = h.tool(
        &me,
        "start_agent",
        json!({"task": "x", "folder": shop, "account": "Claude 2"}),
    );
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let tab = new["id"].as_str().unwrap().to_string();
    let rests =
        |s: &Value| s["tabs"][&tab]["switching"].is_null() && s["tabs"][&tab]["status"] == "idle";
    until(&mut c, "it rests", rests).await;
    h.saved("its session on the other account", |l| {
        l["tabs"][&tab]["account"] == ".claude2" && l["tabs"][&tab]["agent"]["session"].is_string()
    })
    .await;

    drop(c);
    h.reboot();
    let home = h.home();
    let of = |account: &str| home.join(account).join(".claude.json");
    std::fs::write(of(".claude2"), "{}").unwrap();
    h.run();
    let mut c = h.connect().await;
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    until(&mut c, "it is resumed", rests).await;
    assert_eq!(h.claude_calls().last().unwrap()["args"][0], "--resume");
    assert_eq!(trusted(&h), [key(&shop)]);

    let to = |account: &str| json!({"agent": tab, "action": "switch", "account": account});
    let calls = h.claude_calls().len();
    let said = h.tool(&me, "control_agent", to("Claude 3"));
    assert!(
        eventually(|| h.claude_calls().len() > calls).await,
        "{said}"
    );
    until(&mut c, "it moved", rests).await;
    let theirs = std::fs::read_to_string(of(".claude3")).unwrap();
    let theirs: Value = serde_json::from_str(&theirs).unwrap();
    assert_eq!(
        theirs["projects"][key(&shop)]["hasTrustDialogAccepted"],
        true
    );

    let said = h.tool(&me, "control_agent", to("Codex"));
    assert!(
        eventually(|| !h.agent_calls(&tab).is_empty()).await,
        "{said}"
    );
    let args = args_of(&h, &tab).await;
    let shown = key(&shop).replace('/', "\\");
    let trusts = |a: &String| a.starts_with("projects=") && a.contains(&format!("'{shown}'"));
    assert!(args.iter().any(trusts), "{args:?}");
}
