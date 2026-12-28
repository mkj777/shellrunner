#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[tokio::test]
async fn the_chat_hands_out_a_task_the_list_keeps_it_and_its_agent_works_alone() {
    let (mut h, mut c, repo) = host().await;
    let opened = c
        .request("workspace.create", json!({"cwd": repo}))
        .await
        .unwrap();
    expect_text(&mut c, opened["tab"].as_str().unwrap(), "> ").await;
    let known = |r: &Value| r["entries"].to_string().contains("\"app\"");
    let end = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < end {
        if known(&c.request("recent.list", json!({})).await.unwrap()) {
            break;
        }
        pause().await;
    }

    let listed = h.desktop(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    ]);
    let told = listed[0]["result"]["instructions"].as_str().unwrap();
    assert!(!told.contains("approv"), "{told}");
    for rule in [
        "at most three short questions",
        "never do the work",
        "nobody waits",
        "without ids, paths or links",
    ] {
        assert!(told.contains(rule), "{rule}: {told}");
    }
    let names = listed[1]["result"]["tools"].to_string();
    assert!(
        names.contains("\"start_task\"") && names.contains("\"tasks\""),
        "{names}"
    );
    assert!(
        !names.contains("\"start_agent\"") && !names.contains("\"finish_task\""),
        "{names}"
    );

    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "", "task": "x", "project": "app"}),
    );
    assert!(error && said.contains("title"), "{said}");
    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "Snooze", "task": "x", "project": "nothing"}),
    );
    assert!(
        error && said.contains("app") && said.contains("folder"),
        "{said}"
    );
    assert!(tasks(&mut c).await.is_empty());

    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "Snooze mails", "task": "Mails can be snoozed until tomorrow.",
            "project": "app", "skills": ["frontend-design"]}),
    );
    assert!(!error, "{said}");
    assert!(
        said.contains("Snooze mails") && said.contains("Sonnet"),
        "{said}"
    );
    assert_eq!(said.matches(". ").count(), 0, "{said}");
    assert!(
        !said.contains("T1") && !said.contains(":\\") && !said.contains("http"),
        "{said}"
    );

    let t = task_until(&mut c, "Snooze mails", "an agent", |t| {
        t["agent"].is_string()
    })
    .await;
    let tab = t["agent"].as_str().unwrap().to_string();
    assert_eq!(t["state"], "working");
    assert_eq!(t["by"], "the Claude desktop app");
    assert_eq!(t["branch"], "task/snooze-mails-t1");
    assert_eq!(t["skills"], json!(["frontend-design"]));
    assert_eq!(
        Path::new(t["worktree"].as_str().unwrap())
            .file_name()
            .unwrap(),
        "task-snooze-mails-t1"
    );
    idle(&mut c, &tab).await;
    let args = args_of(&h, &tab);
    for wanted in ["--model", "sonnet", "--effort", "medium", "--settings"] {
        assert!(args.contains(&wanted.to_string()), "{wanted} {args:?}");
    }
    let rules = [
        "This is your one task",
        "The user reviews and merges it",
        "Report no progress",
        "finish_task",
    ];
    let started = context_with(&h, &rules).await;
    for rule in rules {
        assert!(started.contains(rule), "{rule}: {started}");
    }
    assert!(!started.contains("other agents"), "{started}");
    assert!(!started.contains("approv"), "{started}");

    let (said, _) = from_desktop(&h, "tasks", json!({}));
    assert!(
        said.contains("Snooze mails") && !said.contains("\"id\""),
        "{said}"
    );
    let before = h.claude_calls().len();
    tasks(&mut c).await;
    assert_eq!(h.claude_calls().len(), before, "reading starts no agent");

    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let own = h.helper(&["mcp"], &tab, &format!("{ask}\n"));
    for tool in ["finish_task", "ask_user"] {
        assert!(own.contains(&format!("\"{tool}\"")), "{tool}: {own}");
    }
    for tool in [
        "send_message",
        "list_agents",
        "subscribe",
        "read_agent_transcript",
        "start_task",
        "request_approval",
    ] {
        assert!(!own.contains(&format!("\"{tool}\"")), "{tool}: {own}");
    }
    for (method, args) in [
        (
            "tasks.start",
            json!({"title": "From the agent", "task": "x", "project": "app"}),
        ),
        ("tasks.stop", json!({"task": "Snooze mails"})),
        ("tasks.note", json!({"task": "Snooze mails", "note": "x"})),
    ] {
        let said = c
            .request(method, json!({"pane": tab, "args": args}))
            .await
            .unwrap_err()
            .to_string();
        assert!(said.contains("not for a task agent"), "{method}: {said}");
    }
    let refused = h.tool(&tab, "send_message", json!({"to": "all", "message": "hi"}));
    assert!(refused.contains("not for a task agent"), "{refused}");
    for (method, params) in [(
        "agents.send",
        json!({"to": opened["tab"], "message": {"from": tab, "from_account": "",
            "from_folder": "", "text": "hi", "at": 0.0}}),
    )] {
        let said = c.request(method, params).await.unwrap_err().to_string();
        assert!(said.contains("not for a task agent"), "{method}: {said}");
    }

    h.kill();
    h.run();
    let mut c = h.connect().await;
    let kept = task_until(&mut c, "Snooze mails", "kept", |_| true).await;
    assert_eq!(kept["agent"], tab.as_str());
    assert_eq!(kept["state"], "working");
}

#[tokio::test]
async fn a_long_title_starts_its_task_and_finds_it_again() {
    let (h, mut c, project) = host().await;

    let whole = "Übersicht der Größen prüfen und anzeigen 🚀 sofort";
    assert!(whole.chars().count() > 40 && whole.chars().count() <= 100);
    let long = "Die Übersicht zeigt alle Größen 🚀 ".repeat(5);
    let long = long.trim();
    assert!(long.chars().count() > 150);
    for title in [whole, long] {
        let (said, error) = from_desktop(
            &h,
            "start_task",
            json!({"title": title, "task": "x", "project": project}),
        );
        assert!(!error, "{said}");
    }
    let listed = tasks(&mut c).await;
    let titles: Vec<&str> = listed.iter().filter_map(|t| t["title"].as_str()).collect();
    assert!(titles.contains(&whole), "{titles:?}");
    let cut = titles
        .iter()
        .find(|t| t.ends_with('…'))
        .unwrap()
        .to_string();
    assert!(cut.chars().count() <= 100, "{cut}");
    assert!(long.starts_with(cut.trim_end_matches('…')), "{cut}");

    for title in [whole, long] {
        task_until(
            &mut c,
            if title == whole { whole } else { &cut },
            "an agent",
            |t| t["agent"].is_string(),
        )
        .await;
        let (said, error) = from_desktop(&h, "add_note", json!({"task": title, "note": "also"}));
        assert!(!error, "{said}");
        let (said, error) = from_desktop(&h, "stop_task", json!({"task": title}));
        assert!(!error, "{said}");
    }
    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "Go on", "task": "x", "project": project, "follows": long}),
    );
    assert!(!error, "{said}");
    let next = task_until(&mut c, "Go on", "listed", |_| true).await;
    assert_eq!(next["follows"], cut.as_str());
}

#[tokio::test]
async fn an_agent_hands_in_with_its_pull_request_or_asks() {
    let (h, mut c, repo) = host().await;
    let tab = handed_out(&h, &mut c, "Snooze mails", &repo).await;
    let finish = |summary: &str| {
        h.tool(
            &tab,
            "finish_task",
            json!({"summary": summary, "decided": "Tomorrow means 8:00.",
            "verified": "Ran the tests.", "pull_request": "7"}),
        )
    };
    let said = finish("One. Two. Three. Four. Five. Six.");
    assert!(said.contains("at most 5"), "{said}");
    let t = task_until(&mut c, "Snooze mails", "listed", |_| true).await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    std::fs::write(worktree.join("b.txt"), "b").unwrap();
    git(&worktree, &["add", "."]);
    git(&worktree, &["commit", "-q", "-m", "snooze"]);
    let open = json!([{"number": 7, "url": "https://github.com/o/app/pull/7", "state": "OPEN"}]);
    put(&h.bin().join("gh-pr.json"), &open.to_string());
    let said = finish("Mails can be snoozed.");
    assert!(said.contains("Handed in"), "{said}");
    let t = task_until(&mut c, "Snooze mails", "done", |t| t["state"] == "done").await;
    assert_eq!(t["pull_request"]["number"], 7);
    assert_eq!(t["result"]["summary"], "Mails can be snoozed.");
    assert_eq!(t["result"]["decided"], "Tomorrow means 8:00.");
    let again = finish("Again.");
    assert!(again.contains("no open task"), "{again}");

    let asking = handed_out_with(
        &h,
        &mut c,
        "Which inbox",
        &repo,
        json!({"model": "haiku", "effort": "low", "worktree": false}),
    )
    .await;
    let t = task_until(&mut c, "Which inbox", "listed", |_| true).await;
    assert!(t["branch"].is_null() && t["worktree"].is_null(), "{t}");
    let said = h.tool(
        &asking,
        "ask_user",
        json!({"question": "Which one?", "options": ["a", "b", "c", "d"]}),
    );
    assert!(said.contains("at most three"), "{said}");
    let said = h.tool(
        &asking,
        "ask_user",
        json!({"question": "Work or home inbox?", "options": ["work", "home"]}),
    );
    assert!(said.contains("End your turn"), "{said}");
    let t = task_until(&mut c, "Which inbox", "needs you", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert_eq!(t["question"]["text"], "Work or home inbox?");
    assert_eq!(t["question"]["options"], json!(["work", "home"]));
    let args = args_of(&h, &asking);
    let after = |flag: &str| &args[args.iter().position(|a| a == flag).unwrap() + 1];
    assert_eq!(after("--model"), "haiku");
    assert_eq!(after("--effort"), "low");
    let said = h.tool(
        &asking,
        "finish_task",
        json!({"summary": "It is the work inbox.", "decided": "", "verified": "Read the config."}),
    );
    assert!(said.contains("done"), "{said}");
    task_until(&mut c, "Which inbox", "done", |t| t["state"] == "done").await;
}

#[tokio::test]
async fn an_agent_that_ends_without_a_result_is_reminded_once() {
    let (h, mut c, repo) = host().await;
    let tab = handed_out(&h, &mut c, "Look around", &repo).await;
    type_line(&mut c, &tab, "work a").await;
    let reminded = || h.prompt_context().contains("your task is still open");
    assert!(eventually(reminded).await, "{}", h.prompt_context());
    let answers = |t: &str| t.matches("GOT: ").count();
    let end = std::time::Instant::now() + PATIENCE;
    while answers(&text(&mut c, &tab).await) < 2 {
        assert!(std::time::Instant::now() < end, "no turn for the reminder");
        pause().await;
    }
    expect_box_after(&mut c, &tab, "GOT: ").await;
    idle(&mut c, &tab).await;
    type_line(&mut c, &tab, "work b").await;
    let t = task_until(&mut c, "Look around", "needs you", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert_eq!(t["question"]["text"], "It ended without a result.");
    assert_eq!(
        h.prompt_context()
            .matches("your task is still open")
            .count(),
        1
    );
    assert!(
        !h.prompt_context().contains("send_message"),
        "{}",
        h.prompt_context()
    );

    let turn = h.hold_turns();
    type_line(&mut c, &tab, "work on").await;
    task_until(&mut c, "Look around", "working again", |t| {
        t["state"] == "working"
    })
    .await;
    drop(turn);
    task_until(&mut c, "Look around", "needs you again", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert_eq!(
        h.prompt_context()
            .matches("your task is still open")
            .count(),
        1
    );
}

const TYPE_INTO: &str = r#"param($pipe, $tab, $out)
$p = [System.IO.Pipes.NamedPipeClientStream]::new('.', $pipe.Replace('\\.\pipe\', ''), [System.IO.Pipes.PipeDirection]::InOut)
$p.Connect(10000)
$body = [Text.Encoding]::UTF8.GetBytes('{"id":7,"method":"term.input","params":{"tab":"' + $tab + '","data":"INTRUDER","user":true}}')
$p.Write([BitConverter]::GetBytes([int]($body.Length + 1)), 0, 4)
$p.WriteByte(0)
$p.Write($body, 0, $body.Length)
$p.Flush()
function Fill($n) { $b = New-Object byte[] $n; $at = 0; while ($at -lt $n) { $r = $p.Read($b, $at, $n - $at); if ($r -le 0) { exit 1 }; $at += $r }; $b }
while ($true) {
  $len = [BitConverter]::ToInt32((Fill 4), 0)
  $frame = Fill $len
  if ($frame[0] -eq 0) {
    $text = [Text.Encoding]::UTF8.GetString($frame, 1, $len - 1)
    if ($text.Contains('"id":7')) { Set-Content -LiteralPath $out $text; break }
  }
}
"#;

#[tokio::test]
async fn a_program_in_a_terminal_types_into_no_terminal() {
    let (h, mut c, _) = host().await;
    let (_, target) = workspace(&h, &mut c).await;
    let (_, agent) = workspace(&h, &mut c).await;
    let script = h.work().join("type-into.ps1");
    let out = h.work().join("typed.json");
    std::fs::write(&script, TYPE_INTO).unwrap();
    type_line(
        &mut c,
        &agent,
        &format!(
            "& '{}' '{}' '{target}' '{}'",
            script.display(),
            h.endpoint(),
            out.display()
        ),
    )
    .await;
    let mut answer = String::new();
    let end = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < end {
        answer = std::fs::read_to_string(&out).unwrap_or_default();
        if !answer.is_empty() {
            break;
        }
        pause().await;
    }
    assert!(answer.contains("Only shellrunner's window"), "{answer}");
    type_line(&mut c, &target, "'from the window'").await;
    expect_text(&mut c, &target, "from the window").await;
    assert!(!text(&mut c, &target).await.contains("INTRUDER"));
}
