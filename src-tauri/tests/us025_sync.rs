#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::{Client, VERSION};
use std::path::Path;
use std::time::Duration;

/// Two computers of one tailnet with a Claude and a Codex account.
fn two() -> [Host; 2] {
    let both = computers(2, |h| {
        h.claude_account(".claude");
        h.codex_account(".codex");
    });
    both.try_into().ok().unwrap()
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

/// Two computers of a group that sync automatically.
async fn synced(ha: &Host, hb: &Host) -> (Client, Client) {
    let (mut a, mut b) = shared(ha, hb).await;
    for c in [&mut a, &mut b] {
        c.request("sync.auto", json!({"on": true})).await.unwrap();
    }
    (a, b)
}

/// Two computers of a group that copy only what the user picks.
async fn shared(ha: &Host, hb: &Host) -> (Client, Client) {
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    join(&mut a, &mut b).await;
    until(&mut b, "online", |s| s["peers"][0]["online"] == true).await;
    (a, b)
}

async fn compare(c: &mut Client) -> Value {
    let peer = state(c).await["peers"][0]["id"].clone();
    c.request("sync.compare", json!({"peer": peer}))
        .await
        .unwrap()
}

fn entry<'a>(compared: &'a Value, key: &str) -> &'a Value {
    compared["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["key"] == key)
        .unwrap_or_else(|| panic!("{key} is missing in {compared}"))
}

/// Takes the other computer's version of these entries, as compared.
async fn take(c: &mut Client, compared: &Value, keys: &[&str]) -> Value {
    let peer = state(c).await["peers"][0]["id"].clone();
    let choices: Vec<Value> = keys.iter().map(|k| entry(compared, k).clone()).collect();
    c.request("sync.apply", json!({"peer": peer, "entries": choices}))
        .await
        .unwrap()
}

async fn sync(c: &mut Client) {
    c.request("sync.now", json!({})).await.unwrap();
}

/// Long enough for the host's own sync to have run, if it were on.
async fn sync_ticks() {
    tokio::time::sleep(Duration::from_millis(2500)).await;
}

/// Past the resolution of file times.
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
async fn nothing_is_copied_until_automatic_sync_is_switched_on() {
    let [ha, hb] = two();
    write(&ha, ".claude/CLAUDE.md", "be brief");
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    join(&mut b, &mut a).await;
    until(&mut a, "online", |s| s["peers"][0]["online"] == true).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "", "off by default");
    b.request("sync.auto", json!({"on": true})).await.unwrap();
    sync(&mut b).await;
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "be brief");
}

#[tokio::test]
async fn the_setup_travels_and_nothing_private_with_it() {
    let [ha, hb] = two();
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
#[ignore = "extended"]
async fn what_only_works_on_the_other_system_stays_and_is_named() {
    let [ha, hb] = two();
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
    let [ha, hb] = two();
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
#[ignore = "extended"]
async fn what_cannot_be_read_does_not_count_as_deleted() {
    let [ha, hb] = two();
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
    let [ha, hb] = two();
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
#[ignore = "extended"]
async fn a_linked_skill_is_sent_and_nothing_is_written_through_a_link() {
    let [ha, hb] = two();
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
#[ignore = "extended"]
async fn a_change_reaches_the_other_accounts_that_did_not_change_it() {
    let [ha, hb] = two();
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
async fn only_a_computer_of_the_group_can_read_the_setup() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let [h, _other] = two();
    let mut c = h.connect().await;
    let p = invite(&mut c).await;
    let address = p["address"].as_str().unwrap();
    let (mut phone, _) = tokio_tungstenite::connect_async(format!("ws://{address}/"))
        .await
        .unwrap();
    let mut answers = Vec::new();
    for (id, method, params) in [
        (
            1,
            "hello",
            json!({"protocol": VERSION, "code": p["code"],
                "member": device('a', "iPhone", "phone").member}),
        ),
        (2, "sync.list", json!({})),
        (3, "sync.get", json!({"key": "mcp/docs"})),
        (
            4,
            "sync.put",
            json!({"key": "claude/CLAUDE.md", "data": "00", "expect": null}),
        ),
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
    assert!(answers[0]["error"].is_null(), "{:?}", answers[0]);
    assert!(answers[1]["error"].is_string(), "{:?}", answers[1]);
    assert!(answers[2]["error"].is_string(), "{:?}", answers[2]);
    assert!(answers[3]["error"].is_string(), "{:?}", answers[3]);
    assert!(!h.home().join(".claude/CLAUDE.md").exists());
}

#[tokio::test]
async fn comparing_shows_the_differences_and_copies_nothing() {
    let [ha, hb] = two();
    write(&ha, ".claude/CLAUDE.md", "from a");
    write(&ha, ".claude/agents/review.md", "reviews");
    write(&ha, ".claude/agents/both.md", "same");
    write(&hb, ".claude/agents/both.md", "same");
    write(&hb, ".claude/agents/mine.md", "only b");
    let (_a, mut b) = shared(&ha, &hb).await;
    sync_ticks().await;
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "", "nothing by itself");

    let c = compare(&mut b).await;
    for (key, status) in [
        ("claude/CLAUDE.md", "new"),
        ("claude/agents/review.md", "new"),
        ("claude/agents/both.md", "same"),
        ("claude/agents/mine.md", "here"),
    ] {
        assert_eq!(entry(&c, key)["status"], status, "{key}");
    }
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "");
    assert_eq!(read(&hb, ".claude/agents/review.md"), "");

    let peer = state(&mut b).await["peers"][0]["id"].clone();
    let both = b
        .request(
            "sync.entry",
            json!({"peer": peer, "key": "claude/CLAUDE.md"}),
        )
        .await
        .unwrap();
    assert_eq!(both["theirs"], "from a");
    assert!(both["mine"].is_null(), "{both}");
}

#[tokio::test]
#[ignore = "extended"]
async fn deleted_on_one_side_and_changed_on_the_other_is_a_conflict() {
    let [ha, hb] = two();
    for h in [&ha, &hb] {
        write(h, ".claude/agents/here.md", "both");
        write(h, ".claude/agents/there.md", "both");
    }
    let (_a, mut b) = shared(&ha, &hb).await;
    compare(&mut b).await;
    std::fs::remove_file(hb.home().join(".claude/agents/here.md")).unwrap();
    write(&ha, ".claude/agents/here.md", "edited");
    std::fs::remove_file(ha.home().join(".claude/agents/there.md")).unwrap();
    write(&hb, ".claude/agents/there.md", "edited");

    let c = compare(&mut b).await;
    for key in ["claude/agents/here.md", "claude/agents/there.md"] {
        assert_eq!(entry(&c, key)["status"], "conflict", "{key}");
    }
    let report = take(&mut b, &c, &["claude/agents/here.md"]).await;
    assert_eq!(read(&hb, ".claude/agents/here.md"), "edited");
    assert_eq!(
        report["conflicts"],
        json!([]),
        "there was nothing to save: {report}"
    );
}

#[tokio::test]
#[ignore = "extended"]
async fn only_what_is_picked_is_synced() {
    let [ha, hb] = two();
    write(&ha, ".claude/agents/one.md", "one");
    write(&ha, ".claude/agents/two.md", "two");
    write(&ha, ".claude/CLAUDE.md", "from a");
    write(&hb, ".claude/CLAUDE.md", "from b");
    let (_a, mut b) = shared(&ha, &hb).await;
    let c = compare(&mut b).await;
    assert_eq!(entry(&c, "claude/CLAUDE.md")["status"], "conflict");

    take(&mut b, &c, &["claude/agents/one.md", "claude/CLAUDE.md"]).await;
    assert_eq!(read(&hb, ".claude/agents/one.md"), "one");
    assert_eq!(read(&hb, ".claude/agents/two.md"), "");
    assert_eq!(read(&hb, ".claude/CLAUDE.md"), "from a");
    assert!(holds(&hb.data(), "from b"), "what was replaced is kept");
    let after = compare(&mut b).await;
    assert_eq!(entry(&after, "claude/agents/one.md")["status"], "same");
}

#[tokio::test]
#[ignore = "extended"]
async fn what_changed_since_the_comparison_is_left_alone() {
    let [ha, hb] = two();
    write(&ha, ".claude/agents/one.md", "one");
    write(&ha, ".claude/agents/two.md", "two");
    let (_a, mut b) = shared(&ha, &hb).await;
    let c = compare(&mut b).await;
    write(&ha, ".claude/agents/one.md", "one, edited");
    write(&hb, ".claude/agents/two.md", "written meanwhile");
    let report = take(
        &mut b,
        &c,
        &["claude/agents/one.md", "claude/agents/two.md"],
    )
    .await;
    assert_eq!(read(&hb, ".claude/agents/one.md"), "");
    assert_eq!(read(&hb, ".claude/agents/two.md"), "written meanwhile");
    assert_eq!(report["skipped"].as_array().unwrap().len(), 2, "{report}");
}

#[tokio::test]
#[ignore = "extended"]
async fn what_is_found_but_not_synced_is_named() {
    let [h, _other] = two();
    h.claude_account(".claude2");
    write(&h, ".claude/skills/tdd/SKILL.md", "tests first");
    write(&h, ".claude/skills/tdd/.env", "x");
    write(&h, ".claude2/skills/other/SKILL.md", "elsewhere");
    write(&h, ".agents/skills/loose/SKILL.md", "not linked");
    write(
        &h,
        ".claude-lab/skills/foreign-app/SKILL.md",
        "not an account",
    );
    write(
        &h,
        ".claude.json",
        r#"{"mcpServers":{"docs":{"command":"npx","env":{"TOKEN":"very-secret"}}},
            "projects":{"x":{"mcpServers":{"local-db":{}}}}}"#,
    );
    write(
        &h,
        ".claude/settings.json",
        r#"{"enabledPlugins":{"review@team":true,"design@inline":true}}"#,
    );
    write(
        &h,
        ".codex/config.toml",
        concat!(
            "[mcp_servers.node_repl]\ncommand = 'x'\n[mcp_servers.node_repl.env]\nCODEX_CLI_PATH = 'x'\n",
            "[marketplaces.bundled]\nsource_type = 'local'\nsource = 'x'\n",
            "[plugins.\"pdf@bundled\"]\nenabled = true\n",
        ),
    );
    let mut c = h.connect().await;
    let compared = c.request("sync.compare", json!({})).await.unwrap();

    for key in [
        "claude/skills/tdd/SKILL.md",
        "mcp/docs",
        "plugin/review@team",
    ] {
        assert_eq!(entry(&compared, key)["status"], "here");
    }
    let ignored = compared["ignored"].to_string();
    for name in [
        "other",
        "loose",
        "local-db",
        "design@inline",
        "node_repl",
        "bundled",
        "pdf@bundled",
        ".env",
    ] {
        assert!(ignored.contains(name), "{name} in {ignored}");
    }
    assert!(!ignored.contains("foreign-app"), "{ignored}");
    let docs = c
        .request("sync.entry", json!({"key": "mcp/docs"}))
        .await
        .unwrap();
    let shown = docs["mine"].as_str().unwrap();
    assert!(
        shown.contains("TOKEN") && !shown.contains("very-secret"),
        "{shown}"
    );
}

#[tokio::test]
#[ignore = "extended"]
async fn codex_servers_plugins_and_marketplaces_travel_and_the_rest_of_the_config_stays() {
    let [ha, hb] = two();
    write(
        &ha,
        ".codex/config.toml",
        concat!(
            "model = \"a\"\n",
            "[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs-mcp\"]\n",
            "[mcp_servers.docs.env]\nTOKEN = \"very-secret\"\n",
            "[mcp_servers.shellrunner]\ncommand = \"x\"\n",
            "[marketplaces.team]\nsource_type = \"git\"\nsource = \"https://example.com/team.git\"\nlast_updated = \"2026-01-01\"\n",
            "[plugins.\"review@team\"]\nenabled = true\n",
        ),
    );
    let before = "# my notes\nmodel = \"b\"\n\n[tui]\ntheme = \"dark\"\n";
    write(&hb, ".codex/config.toml", before);
    let (_a, mut b) = shared(&ha, &hb).await;
    let c = compare(&mut b).await;
    let keys = [
        "codex-mcp/docs",
        "codex-market/team",
        "codex-plugin/review@team",
    ];
    for key in keys {
        assert_eq!(entry(&c, key)["status"], "new", "{key}");
    }
    assert!(!c["entries"].to_string().contains("codex-mcp/shellrunner"));
    assert_eq!(read(&hb, ".codex/config.toml"), before);

    let peer = state(&mut b).await["peers"][0]["id"].clone();
    let shown = b
        .request("sync.entry", json!({"peer": peer, "key": "codex-mcp/docs"}))
        .await
        .unwrap()["theirs"]
        .to_string();
    assert!(
        shown.contains("TOKEN") && !shown.contains("very-secret"),
        "{shown}"
    );

    take(&mut b, &c, &keys).await;
    let after = read(&hb, ".codex/config.toml");
    assert!(after.starts_with("# my notes\nmodel = \"b\"\n"), "{after}");
    for part in [
        "theme = \"dark\"",
        "[mcp_servers.docs]",
        "[mcp_servers.docs.env]",
        "TOKEN = \"very-secret\"",
        "[marketplaces.team]",
        "[plugins.\"review@team\"]",
    ] {
        assert!(after.contains(part), "{part} in {after}");
    }
    assert!(
        !after.contains("shellrunner") && !after.contains("last_updated"),
        "{after}"
    );
    let again = compare(&mut b).await;
    for key in keys {
        assert_eq!(entry(&again, key)["status"], "same", "{key}");
    }
    assert!(holds(&hb.data(), before), "the old config is kept");
}

#[tokio::test]
#[ignore = "extended"]
async fn what_the_codex_app_set_up_here_is_never_replaced() {
    let [ha, hb] = two();
    write(
        &ha,
        ".codex/config.toml",
        "[marketplaces.bundled]\nsource_type = \"git\"\nsource = \"https://example.com/x.git\"\n",
    );
    let mine = "[marketplaces.bundled]\nsource_type = \"local\"\nsource = \"x\"\n";
    write(&hb, ".codex/config.toml", mine);
    let (_a, mut b) = shared(&ha, &hb).await;
    let c = compare(&mut b).await;
    assert_eq!(entry(&c, "codex-market/bundled")["status"], "blocked");
    let report = take(&mut b, &c, &["codex-market/bundled"]).await;
    assert_eq!(read(&hb, ".codex/config.toml"), mine);
    assert_eq!(report["skipped"].as_array().unwrap().len(), 1, "{report}");
}

#[tokio::test]
#[ignore = "extended"]
async fn only_real_differences_count_as_different() {
    let [ha, hb] = two();
    let same = [
        (
            ".claude/skills/draw/SKILL.md",
            "# Draw\r\nlines\r\n",
            "# Draw\nlines\n",
        ),
        (".claude/agents/review.md", "\u{feff}reviews", "reviews"),
        (".claude/CLAUDE.md", "one\r\ntwo", "one\ntwo"),
    ];
    for (path, there, here) in same {
        write(&ha, path, there);
        write(&hb, path, here);
    }
    write(&ha, ".claude/skills/draw/logo.bin", "a\u{0}\r\nb");
    write(&hb, ".claude/skills/draw/logo.bin", "a\u{0}\nb");
    write(
        &ha,
        ".claude.json",
        r#"{"mcpServers":{"docs":{"command":"docs","args":["-y"]}}}"#,
    );
    write(
        &hb,
        ".claude.json",
        r#"{"mcpServers":{"docs":{"args":["-y"],"command":"docs"}}}"#,
    );
    write(
        &ha,
        ".claude/settings.json",
        r#"{"enabledPlugins":{"paint@shop":true}}"#,
    );
    write(
        &hb,
        ".claude/settings.json",
        r#"{"enabledPlugins":{"paint@shop":false}}"#,
    );
    write(&ha, ".claude/commands/new.md", "first\r\nsecond\r\n");
    let (_a, mut b) = shared(&ha, &hb).await;

    let compared = compare(&mut b).await;
    for key in [
        "claude/skills/draw/SKILL.md",
        "claude/agents/review.md",
        "claude/CLAUDE.md",
        "mcp/docs",
    ] {
        assert_eq!(entry(&compared, key)["status"], "same", "{key}");
    }
    for key in ["claude/skills/draw/logo.bin", "plugin/paint@shop"] {
        assert_ne!(entry(&compared, key)["status"], "same", "{key}");
    }
    let mut keys: Vec<&str> = compared["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["key"].as_str().unwrap())
        .collect();
    let all = keys.len();
    keys.dedup();
    assert_eq!(keys.len(), all, "{keys:?}");

    let report = take(&mut b, &compared, &["claude/commands/new.md"]).await;
    assert_eq!(report["skipped"], json!([]));
    assert_eq!(read(&hb, ".claude/commands/new.md"), "first\r\nsecond\r\n");
}

/// Applies one choice per entry: `theirs`, `mine` or `none`.
async fn choose(c: &mut Client, compared: &Value, choices: &[(&str, &str)]) -> Value {
    let peer = state(c).await["peers"][0]["id"].clone();
    let entries: Vec<Value> = choices
        .iter()
        .map(|(key, side)| {
            let mut chosen = entry(compared, key).clone();
            chosen["use"] = json!(side);
            chosen
        })
        .collect();
    c.request("sync.apply", json!({"peer": peer, "entries": entries}))
        .await
        .unwrap()
}

#[tokio::test]
async fn either_side_can_be_chosen_and_deletions_reach_both() {
    let [ha, hb] = two();
    write(&ha, ".claude/CLAUDE.md", "from a");
    write(&hb, ".claude/CLAUDE.md", "from b");
    write(&ha, ".claude/agents/extra.md", "only on a");
    write(&hb, ".claude/commands/mine.md", "only on b");
    write(&ha, ".claude/skills/old/SKILL.md", "old");
    write(&hb, ".claude/skills/old/SKILL.md", "old");
    write(
        &hb,
        ".claude.json",
        r#"{"mcpServers":{"docs":{"command":"docs"}},"theme":"dark"}"#,
    );
    let (_a, mut b) = shared(&ha, &hb).await;
    let c = compare(&mut b).await;

    let report = choose(
        &mut b,
        &c,
        &[
            ("claude/CLAUDE.md", "mine"),
            ("claude/agents/extra.md", "mine"),
            ("claude/commands/mine.md", "mine"),
            ("mcp/docs", "mine"),
            ("claude/skills/old/SKILL.md", "none"),
        ],
    )
    .await;
    assert_eq!(report["skipped"], json!([]));

    assert_eq!(read(&ha, ".claude/CLAUDE.md"), "from b");
    assert!(holds(&ha.data(), "from a"), "what was replaced is kept");
    assert_eq!(read(&ha, ".claude/agents/extra.md"), "");
    assert!(holds(&ha.data(), "only on a"), "what was deleted is kept");
    assert_eq!(read(&ha, ".claude/commands/mine.md"), "only on b");
    assert_eq!(
        json_at(&ha, ".claude.json")["mcpServers"]["docs"]["command"],
        "docs"
    );
    assert!(!ha.home().join(".claude/skills/old").exists());
    assert!(!hb.home().join(".claude/skills/old").exists());

    let after = compare(&mut b).await;
    for e in after["entries"].as_array().unwrap() {
        assert_eq!(e["status"], "same", "{e}");
    }

    write(&hb, ".claude/commands/mine.md", "changed on b");
    let c = compare(&mut b).await;
    choose(&mut b, &c, &[("claude/commands/mine.md", "theirs")]).await;
    assert_eq!(read(&hb, ".claude/commands/mine.md"), "only on b");
}

#[tokio::test]
#[ignore = "extended"]
async fn nothing_is_written_there_if_it_changed_or_it_left_the_group() {
    let [ha, hb] = two();
    write(&ha, ".claude/CLAUDE.md", "from a");
    write(&hb, ".claude/CLAUDE.md", "from b");
    let (mut a, mut b) = shared(&ha, &hb).await;
    let c = compare(&mut b).await;

    write(&ha, ".claude/CLAUDE.md", "changed since");
    let report = choose(&mut b, &c, &[("claude/CLAUDE.md", "mine")]).await;
    assert_eq!(report["skipped"][0]["reason"], "changed since you compared");
    assert_eq!(read(&ha, ".claude/CLAUDE.md"), "changed since");

    let c = compare(&mut b).await;
    let peer = state(&mut b).await["peers"][0]["id"].clone();
    a.request("group.leave", json!({})).await.unwrap();
    let mut chosen = entry(&c, "claude/CLAUDE.md").clone();
    chosen["use"] = json!("mine");
    let refused = b
        .request("sync.apply", json!({"peer": peer, "entries": [chosen]}))
        .await;
    assert!(refused.is_err() || refused.unwrap()["skipped"][0].is_object());
    assert_eq!(read(&ha, ".claude/CLAUDE.md"), "changed since");
}
