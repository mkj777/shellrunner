#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::Path;
use std::time::Duration;

fn computer() -> Host {
    let mut h = Host::dirs().env("SHELLRUNNER_REMOTE_BIND", "127.0.0.1");
    h.claude_account(".claude");
    h.codex_account(".codex");
    h.run();
    h
}

fn write(h: &Host, path: &str, content: &str) {
    let file = h.home().join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, content).unwrap();
}

fn read(h: &Host, path: &str) -> String {
    std::fs::read_to_string(h.home().join(path)).unwrap_or_default()
}

fn json_at(h: &Host, path: &str) -> Value {
    serde_json::from_str(&read(h, path)).unwrap_or_default()
}

async fn lets_in(user: &mut Client, owner: &mut Client) {
    owner
        .request("remote.enable", json!({"on": true}))
        .await
        .unwrap();
    let link = owner.request("remote.pair", json!({})).await.unwrap()["url"].clone();
    user.request("peer.add", json!({"link": link}))
        .await
        .unwrap();
    until(user, "online", |s| s["peers"][0]["online"] == true).await;
}

/// Two computers that may use each other, with sync switched on.
async fn synced(ha: &Host, hb: &Host) -> (Client, Client) {
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    lets_in(&mut a, &mut b).await;
    lets_in(&mut b, &mut a).await;
    for c in [&mut a, &mut b] {
        c.request("sync.enable", json!({"on": true})).await.unwrap();
    }
    (a, b)
}

async fn sync(c: &mut Client) {
    c.request("sync.now", json!({})).await.unwrap();
}

/// Past the resolution of file times, so that "newer" means something.
async fn later() {
    tokio::time::sleep(Duration::from_millis(1100)).await;
}

/// Whether any file below `dir` has exactly this content.
fn holds(dir: &Path, content: &str) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().map(|e| e.path()).any(|p| {
            if p.is_dir() {
                holds(&p, content)
            } else {
                std::fs::read_to_string(p).is_ok_and(|t| t == content)
            }
        })
    })
}

#[tokio::test]
async fn nothing_is_synced_until_both_computers_switch_it_on() {
    let (ha, hb) = (computer(), computer());
    write(&ha, ".claude/CLAUDE.md", "be brief");
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    lets_in(&mut b, &mut a).await;
    sync(&mut b).await;
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "");
    b.request("sync.enable", json!({"on": true})).await.unwrap();
    sync(&mut b).await;
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "", "a has not agreed");
    a.request("sync.enable", json!({"on": true})).await.unwrap();
    sync(&mut b).await;
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "be brief");
}

#[tokio::test]
async fn the_setup_travels_and_nothing_private_with_it() {
    let (ha, hb) = (computer(), computer());
    write(&ha, ".claude/CLAUDE.md", "be brief");
    write(&ha, ".claude/agents/review.md", "reviews");
    write(&ha, ".claude/commands/ship.md", "ships");
    write(&ha, ".claude/skills/tdd/SKILL.md", "tests first");
    write(&ha, ".claude/skills/tdd/ref/a.txt", "more");
    write(&ha, ".claude/output-styles/short.md", "short");
    write(&ha, ".codex/AGENTS.md", "codex rules");
    write(&ha, ".codex/skills/draw/SKILL.md", "draws");
    write(&ha, ".claude/skills/synced/x/SKILL.md", "from claude.ai");
    write(&ha, ".claude/history.jsonl", "prompts");
    write(
        &ha,
        ".claude.json",
        r#"{"machineID":"a","userID":"u","mcpServers":{
            "docs":{"command":"npx","args":["-y","docs-mcp"]},
            "shellrunner":{"command":"C:\\x\\shellrunner-agent.exe"}}}"#,
    );
    write(
        &ha,
        ".claude/settings.json",
        r#"{"model":"opus","statusLine":{"command":"x"},
            "enabledPlugins":{"review@team":true,"docs@synced":true},
            "extraKnownMarketplaces":{"team":{"source":{"source":"github","repo":"me/team"}}}}"#,
    );
    write(&hb, ".claude.json", r#"{"machineID":"b","mcpServers":{}}"#);
    write(&hb, ".claude/settings.json", r#"{"model":"haiku"}"#);
    let (_a, mut b) = synced(&ha, &hb).await;
    sync(&mut b).await;

    for (path, content) in [
        (".claude/CLAUDE.md", "be brief"),
        (".claude/agents/review.md", "reviews"),
        (".claude/commands/ship.md", "ships"),
        (".claude/skills/tdd/SKILL.md", "tests first"),
        (".claude/skills/tdd/ref/a.txt", "more"),
        (".claude/output-styles/short.md", "short"),
        (".codex/AGENTS.md", "codex rules"),
        (".codex/skills/draw/SKILL.md", "draws"),
    ] {
        assert_eq!(read(&hb, path), content, "{path}");
    }
    assert_eq!(read(&hb, ".claude/skills/synced/x/SKILL.md"), "");
    assert_eq!(read(&hb, ".claude/history.jsonl"), "");
    let config = json_at(&hb, ".claude.json");
    assert_eq!(config["machineID"], "b");
    assert!(config.get("userID").is_none());
    assert_eq!(config["mcpServers"]["docs"]["args"][1], "docs-mcp");
    assert!(config["mcpServers"].get("shellrunner").is_none());
    let settings = json_at(&hb, ".claude/settings.json");
    assert_eq!(settings["model"], "haiku");
    assert!(settings.get("statusLine").is_none());
    assert_eq!(settings["enabledPlugins"], json!({"review@team": true}));
    assert_eq!(
        settings["extraKnownMarketplaces"]["team"]["source"]["repo"],
        "me/team"
    );
}

#[tokio::test]
async fn what_only_works_on_the_other_system_stays_and_is_named() {
    let (ha, hb) = (computer(), computer());
    write(
        &ha,
        ".claude.json",
        r#"{"mcpServers":{"mac":{"command":"/Users/me/bin/tool"}}}"#,
    );
    let (_a, mut b) = synced(&ha, &hb).await;
    sync(&mut b).await;
    assert!(json_at(&hb, ".claude.json")["mcpServers"]
        .get("mac")
        .is_none());
    let s = state(&mut b).await;
    let skipped = s["sync"]["skipped"].to_string();
    assert!(
        skipped.contains("mcp/mac") && skipped.contains("macOS"),
        "{skipped}"
    );
}

#[tokio::test]
async fn changes_and_deletions_travel_both_ways() {
    let (ha, hb) = (computer(), computer());
    write(&ha, ".claude/agents/one.md", "one");
    write(&ha, ".claude/agents/two.md", "two");
    let (mut a, mut b) = synced(&ha, &hb).await;
    sync(&mut b).await;
    sync(&mut a).await;

    later().await;
    write(&hb, ".claude/agents/one.md", "one, better");
    std::fs::remove_file(ha.home().join(".claude/agents/two.md")).unwrap();
    sync(&mut a).await;
    sync(&mut b).await;
    assert_eq!(read(&ha, ".claude/agents/one.md"), "one, better");
    assert!(!hb.home().join(".claude/agents/two.md").exists());
    sync(&mut a).await;
    assert!(
        !ha.home().join(".claude/agents/two.md").exists(),
        "stays deleted"
    );

    later().await;
    std::fs::remove_file(ha.home().join(".claude/agents/one.md")).unwrap();
    write(&hb, ".claude/agents/one.md", "one, newest");
    sync(&mut a).await;
    assert_eq!(
        read(&ha, ".claude/agents/one.md"),
        "one, newest",
        "a change wins over a deletion"
    );
}

#[tokio::test]
async fn what_cannot_be_read_does_not_count_as_deleted() {
    let (ha, hb) = (computer(), computer());
    write(&ha, ".claude/CLAUDE.md", "be brief");
    write(
        &ha,
        ".claude/settings.json",
        r#"{"enabledPlugins":{"review@team":true}}"#,
    );
    let (mut a, mut b) = synced(&ha, &hb).await;
    sync(&mut b).await;
    sync(&mut a).await;

    later().await;
    write(&ha, ".claude/CLAUDE.md", &"x".repeat(1024 * 1024 + 1));
    write(&ha, ".claude/settings.json", "{ broken");
    sync(&mut b).await;
    sync(&mut a).await;
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "be brief");
    assert_eq!(
        json_at(&hb, ".claude/settings.json")["enabledPlugins"],
        json!({"review@team": true})
    );
}

#[tokio::test]
async fn changed_on_both_sides_the_newer_wins_and_the_other_is_kept() {
    let (ha, hb) = (computer(), computer());
    write(&ha, ".claude/CLAUDE.md", "start");
    let (mut a, mut b) = synced(&ha, &hb).await;
    sync(&mut b).await;
    sync(&mut a).await;

    write(&ha, ".claude/CLAUDE.md", "from a");
    later().await;
    write(&hb, ".claude/CLAUDE.md", "from b, later");
    sync(&mut a).await;
    sync(&mut b).await;
    assert_eq!(read(&ha, ".claude/CLAUDE.md"), "from b, later");
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "from b, later");
    let s = state(&mut a).await;
    let conflict = &s["sync"]["conflicts"][0];
    assert_eq!(conflict["key"], "claude/CLAUDE.md", "{s}");
    let kept = std::fs::read_to_string(conflict["saved"].as_str().unwrap()).unwrap();
    assert_eq!(kept, "from a");
    assert!(Path::new(conflict["saved"].as_str().unwrap()).starts_with(ha.data()));
}

#[tokio::test]
async fn a_linked_skill_is_sent_and_nothing_is_written_through_a_link() {
    let (ha, hb) = (computer(), computer());
    write(&ha, "repo/SKILL.md", "linked skill");
    write(&hb, "mine/SKILL.md", "my own repo");
    for (h, target) in [(&ha, "repo"), (&hb, "mine")] {
        let link = h.home().join(".claude").join("skills").join("shared");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(h.home().join(target))
            .output()
            .unwrap();
        assert!(made.status.success());
    }
    write(&ha, "repo2/SKILL.md", "another");
    std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(ha.home().join(".claude").join("skills").join("other"))
        .arg(ha.home().join("repo2"))
        .output()
        .unwrap();
    let (_a, mut b) = synced(&ha, &hb).await;
    later().await;
    write(&ha, "repo/SKILL.md", "linked skill, newer");
    sync(&mut b).await;
    sync(&mut b).await;
    assert!(!holds(&hb.data(), "my own repo"), "no copies pile up");
    assert_eq!(read(&hb, ".claude/skills/other/SKILL.md"), "another");
    assert_eq!(read(&hb, "mine/SKILL.md"), "my own repo");
    let s = state(&mut b).await;
    assert!(
        s["sync"]["skipped"].to_string().contains("link"),
        "{}",
        s["sync"]
    );
}

#[tokio::test]
async fn a_change_reaches_the_other_accounts_that_did_not_change_it() {
    let (ha, hb) = (computer(), computer());
    hb.claude_account(".claude2");
    hb.claude_account(".claude3");
    write(&hb, ".claude3/CLAUDE.md", "my own rules");
    write(&ha, ".claude/CLAUDE.md", "be brief");
    let (_a, mut b) = synced(&ha, &hb).await;
    sync(&mut b).await;
    assert_eq!(read(&hb, ".claude2/CLAUDE.md"), "be brief");
    assert_eq!(read(&hb, ".claude3/CLAUDE.md"), "my own rules");
}

#[tokio::test]
async fn only_a_paired_computer_can_read_the_setup() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let h = computer();
    let mut c = h.connect().await;
    c.request("sync.enable", json!({"on": true})).await.unwrap();
    c.request("remote.enable", json!({"on": true}))
        .await
        .unwrap();
    let p = c.request("remote.pair", json!({})).await.unwrap();
    let address = p["address"].as_str().unwrap();
    let (mut phone, _) = tokio_tungstenite::connect_async(format!("ws://{address}/"))
        .await
        .unwrap();
    let mut answers = Vec::new();
    for (id, method, params) in [
        (1, "hello", json!({"protocol": 1, "code": p["code"]})),
        (2, "sync.list", json!({})),
        (3, "sync.get", json!({"key": "mcp/docs"})),
    ] {
        let request = json!({"id": id, "method": method, "params": params});
        phone
            .send(Message::text(request.to_string()))
            .await
            .unwrap();
        loop {
            let Some(Ok(Message::Text(t))) = phone.next().await else {
                continue;
            };
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["id"] == id {
                answers.push(v);
                break;
            }
        }
    }
    assert!(answers[1]["error"].is_string(), "{:?}", answers[1]);
    assert!(answers[2]["error"].is_string(), "{:?}", answers[2]);
}
