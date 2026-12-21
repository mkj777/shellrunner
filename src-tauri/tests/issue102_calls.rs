#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::process::Child;

/// A host with a fake Claude in a terminal: its tab and session.
async fn setup() -> (Host, Client, String, String) {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    let text = expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    until(&mut c, "the agent", |s| {
        s["tabs"][&tab]["agent"] == "claude"
    })
    .await;
    let session = text.split("FAKE CLAUDE READY ").nth(1).unwrap();
    let session = session.split_whitespace().next().unwrap().to_string();
    (h, c, tab, session)
}

struct Hooks<'a> {
    h: &'a Host,
    tab: &'a str,
    session: &'a str,
}

impl Hooks<'_> {
    fn input(&self, event: &str, command: &str) -> String {
        json!({"hook_event_name": event, "session_id": self.session, "tool_name": "Bash",
            "tool_input": {"command": command, "description": "for the test"},
            "cwd": "C:\\", "reason": "[Git Destructive]"})
        .to_string()
    }

    fn waits(&self, event: &str, command: &str) -> Child {
        self.h
            .helper_child(&["hook"], self.tab, &self.input(event, command))
    }

    /// What the hook before a tool says to a call.
    fn before(&self, command: &str) -> Value {
        let out = self
            .h
            .helper(&["hook"], self.tab, &self.input("PreToolUse", command));
        output(&out)["permissionDecision"].clone()
    }
}

fn output(text: &str) -> Value {
    serde_json::from_str::<Value>(text.trim()).unwrap_or_default()["hookSpecificOutput"].clone()
}

fn printed(hook: Child) -> String {
    String::from_utf8_lossy(&hook.wait_with_output().unwrap().stdout).into_owned()
}

/// What a hook that wakes its agent ended with.
fn woke(hook: Child) -> String {
    let out = hook.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(2), "{text}");
    text
}

/// The entry of the open call with this command, once it is there.
async fn open(c: &mut Client, command: &str) -> Value {
    let find = |s: &Value| {
        let calls = s["calls"].as_array().cloned().unwrap_or_default();
        calls.into_iter().find(|a| a["call"] == command)
    };
    find(&until(c, command, |s| find(s).is_some()).await).unwrap()
}

async fn none_open(c: &mut Client) {
    until(c, "nothing waits", |s| s["calls"] == json!([])).await;
}

async fn decide(c: &mut Client, call: &Value, yes: bool) -> Result<Value, String> {
    c.request("calls.decide", json!({"id": call["id"], "yes": yes}))
        .await
}

#[tokio::test]
async fn an_open_prompt_is_answered_here_or_in_the_terminal() {
    let (h, mut c, tab, session) = setup().await;
    let hooks = Hooks {
        h: &h,
        tab: &tab,
        session: &session,
    };
    type_line(&mut c, &tab, "dialog").await;
    expect_text(&mut c, &tab, "Do you want to proceed?").await;

    let waits = hooks.waits("PermissionRequest", "git push --force");
    let call = open(&mut c, "git push --force").await;
    assert_eq!(call["kind"], "prompt");
    assert_eq!(call["tool"], "Bash");
    assert_eq!(call["cwd"], "C:\\");
    decide(&mut c, &call, true).await.unwrap();
    let said = printed(waits);
    assert_eq!(output(&said)["decision"], json!({"behavior": "allow"}));
    assert!(decide(&mut c, &call, false).await.is_err(), "answered once");

    let waits = hooks.waits("PermissionRequest", "rm -r dist");
    let call = open(&mut c, "rm -r dist").await;
    decide(&mut c, &call, false).await.unwrap();
    assert_eq!(output(&printed(waits))["decision"]["behavior"], "deny");

    // Claude Code ends the hook when the prompt is cancelled in the terminal.
    let mut waits = hooks.waits("PermissionRequest", "git clean -fd");
    let call = open(&mut c, "git clean -fd").await;
    waits.kill().unwrap();
    waits.wait().unwrap();
    none_open(&mut c).await;
    assert!(decide(&mut c, &call, true).await.is_err());

    // The hook runs on when the prompt was answered in the terminal, but the input box is back.
    type_line(&mut c, &tab, "hello").await;
    expect_box_after(&mut c, &tab, "GOT: hello").await;
    let waits = hooks.waits("PermissionRequest", "git stash drop");
    assert_eq!(printed(waits), "", "no decision");
    none_open(&mut c).await;
}

#[tokio::test]
async fn a_yes_lets_exactly_the_blocked_call_run_once_and_a_no_does_not() {
    let (h, mut c, tab, session) = setup().await;
    let hooks = Hooks {
        h: &h,
        tab: &tab,
        session: &session,
    };
    let waits = hooks.waits("PermissionDenied", "git push -f");
    let call = open(&mut c, "git push -f").await;
    assert_eq!(call["kind"], "blocked");
    assert_eq!(call["reason"], "[Git Destructive]");
    assert_eq!(call["about"], "for the test");
    // Blocked again while it waits: still one entry.
    assert_eq!(printed(hooks.waits("PermissionDenied", "git push -f")), "");
    assert_eq!(state(&mut c).await["calls"].as_array().unwrap().len(), 1);
    assert!(hooks.before("git push -f").is_null(), "no answer yet");

    decide(&mut c, &call, true).await.unwrap();
    let said = woke(waits);
    for part in [
        "said yes",
        "Tool: Bash",
        r#"Input: {"command":"git push -f"}"#,
        r"Folder: C:\",
    ] {
        assert!(said.contains(part), "{part} in {said}");
    }
    assert!(hooks.before("git push -f origin main").is_null(), "changed");
    assert_eq!(hooks.before("git push -f"), "allow");
    assert!(hooks.before("git push -f").is_null(), "once");

    let waits = hooks.waits("PermissionDenied", "git reset --hard");
    let call = open(&mut c, "git reset --hard").await;
    decide(&mut c, &call, false).await.unwrap();
    assert!(woke(waits).contains("said no"));
    assert!(hooks.before("git reset --hard").is_null());
    let again = hooks.waits("PermissionDenied", "git reset --hard");
    assert_eq!(printed(again), "", "a no stays a no");
    none_open(&mut c).await;
}

#[tokio::test]
async fn a_call_waits_on_without_its_hook_and_over_a_restart_of_the_host() {
    let (mut h, mut c, tab, session) = setup().await;
    let hooks = Hooks {
        h: &h,
        tab: &tab,
        session: &session,
    };
    let mut waits = hooks.waits("PermissionDenied", "git clean -fd");
    let call = open(&mut c, "git clean -fd").await;
    waits.kill().unwrap();
    waits.wait().unwrap();
    decide(&mut c, &call, true).await.unwrap();
    expect_text(&mut c, &tab, "New message from shellrunner").await;
    assert_eq!(hooks.before("git clean -fd"), "allow");

    let waits = hooks.waits("PermissionRequest", "npm publish");
    let first = open(&mut c, "npm publish").await;
    drop(c);
    h.kill();
    h.run();
    let mut c = h.connect().await;
    let call = open(&mut c, "npm publish").await;
    assert_ne!(first["id"], call["id"]);
    assert!(decide(&mut c, &first, true).await.is_err());
    decide(&mut c, &call, true).await.unwrap();
    assert_eq!(output(&printed(waits))["decision"]["behavior"], "allow");
}

#[tokio::test]
async fn a_hook_of_a_conversation_that_is_over_ends_and_holds_nothing() {
    let (h, mut c, tab, _) = setup().await;
    let hooks = Hooks {
        h: &h,
        tab: &tab,
        session: "00000000-0000-4000-8000-000000000000",
    };
    for event in ["PermissionDenied", "PermissionRequest"] {
        assert_eq!(printed(hooks.waits(event, "git push -f")), "", "{event}");
    }
    assert_eq!(state(&mut c).await["calls"], json!([]));
}

const ASK: &str = r#"param($pipe, $request, $out)
$p = [System.IO.Pipes.NamedPipeClientStream]::new('.', $pipe.Replace('\\.\pipe\', ''), [System.IO.Pipes.PipeDirection]::InOut)
$p.Connect(10000)
$body = [IO.File]::ReadAllBytes($request)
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
async fn no_agent_says_yes_or_pairs_a_device_that_could() {
    let mut h = Host::dirs()
        .env("SHELLRUNNER_REMOTE_BIND", "127.0.0.1")
        .env("SHELLRUNNER_TRUST_CLAIMED", "0")
        .env("SHELLRUNNER_TRUST_WINDOW", "1");
    h.claude_account(".claude");
    h.run();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let (_, agent) = workspace(&h, &mut c).await;
    let input = h.work().join("blocked.json");
    std::fs::write(
        &input,
        json!({"hook_event_name": "PermissionDenied", "session_id": "s1", "tool_name": "Bash",
            "tool_input": {"command": "git push -f"}, "cwd": "C:\\", "reason": "[Git Destructive]"})
        .to_string(),
    )
    .unwrap();
    let hook = format!("Get-Content '{}' | & '{EXE}' agent hook", input.display());
    type_line(&mut c, &tab, &hook).await;
    let call = open(&mut c, "git push -f").await;

    let script = h.work().join("ask.ps1");
    std::fs::write(&script, ASK).unwrap();
    for (n, (method, params)) in [
        ("calls.decide", json!({"id": call["id"], "yes": true})),
        (
            "calls.decide",
            json!({"id": call["id"], "yes": true, "pane": tab, "user": true}),
        ),
        ("group.invite", json!({})),
        ("group.join", json!({"code": "123456"})),
    ]
    .into_iter()
    .enumerate()
    {
        let request = h.work().join(format!("request-{n}.json"));
        let out = h.work().join(format!("answer-{n}.json"));
        let body = json!({"id": 7, "method": method, "params": params});
        std::fs::write(&request, body.to_string()).unwrap();
        let line = format!(
            "& '{}' '{}' '{}' '{}'",
            script.display(),
            h.endpoint(),
            request.display(),
            out.display()
        );
        type_line(&mut c, &agent, &line).await;
        let read = || std::fs::read_to_string(&out).unwrap_or_default();
        assert!(eventually(60, || !read().trim().is_empty()).await);
        assert!(read().contains("Only the user"), "{method}: {}", read());
    }
    assert_eq!(open(&mut c, "git push -f").await["id"], call["id"]);

    decide(&mut c, &call, true).await.unwrap();
    expect_text(&mut c, &tab, "said yes in shellrunner").await;
}
