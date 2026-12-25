#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::time::Duration;

/// Two computers of a group; `b` has made-up screens.
async fn pair() -> (Vec<Host>, Client, Client, String) {
    let hosts = computers(2, |h| {
        h.claude_account(".claude");
        h.set_env("SHELLRUNNER_SCREENS", "fake");
    });
    let mut a = hosts[0].connect().await;
    let mut b = hosts[1].connect().await;
    let id = join(&mut a, &mut b).await;
    (hosts, a, b, id)
}

async fn event(c: &mut Client, name: &str) -> Value {
    let named = |c: &Client| c.events.iter().any(|e| e["event"] == name);
    assert!(c.wait(PATIENCE, named).await, "no event {name}");
    let at = c.events.iter().position(|e| e["event"] == name).unwrap();
    c.events.remove(at).unwrap()["data"].clone()
}

async fn picture(c: &mut Client, screen: &str) -> Vec<u8> {
    let came = |c: &Client| c.output.contains_key(screen);
    assert!(c.wait(PATIENCE, came).await, "no picture of {screen}");
    c.output.remove(screen).unwrap()
}

fn number(picture: &[u8], at: usize) -> usize {
    u32::from_le_bytes(picture[at..at + 4].try_into().unwrap()) as usize
}

#[tokio::test]
async fn every_screen_arrives_in_full_size_and_the_next_picture_waits_until_one_is_shown() {
    let (hosts, _a, _b, id) = pair().await;
    let mut feed = hosts[0].connect().await;
    feed.request("screens.watch", json!({"peer": id}))
        .await
        .unwrap();
    let about = event(&mut feed, "screens").await;
    assert_eq!(about["list"][0]["width"], 640);
    assert_eq!(about["list"][1]["height"], 500);
    let first = picture(&mut feed, "s0").await;
    let epoch = number(&first, 0);
    assert_eq!(about["epoch"], epoch);
    assert_eq!(first[16..18], [0xff, 0xd8], "a JPEG");
    picture(&mut feed, "s1").await;

    let more = |c: &Client| !c.output.is_empty();
    assert!(!feed.wait(Duration::from_secs(1), more).await);
    let shown = json!({"screen": 0, "epoch": epoch});
    let answer = feed.request("screens.next", shown);
    let _ = tokio::time::timeout(Duration::from_millis(500), answer).await;
    let next = picture(&mut feed, "s0").await;
    assert!(next.len() < first.len(), "only what changed");
    assert!(!feed.output.contains_key("s1"));
}

#[tokio::test]
async fn the_capture_ends_with_the_window_and_a_second_one_takes_over() {
    let (mut hosts, _a, b, id) = pair().await;
    let mut first = hosts[0].connect().await;
    let watch = json!({"peer": id});
    first.request("screens.watch", watch.clone()).await.unwrap();
    event(&mut first, "screens").await;
    let mut second = hosts[0].connect().await;
    second.request("screens.watch", watch).await.unwrap();
    assert_eq!(event(&mut first, "trouble").await["kind"], "taken");
    event(&mut second, "screens").await;
    drop(second);
    let logged = |text: &str| hosts[1].log().matches(text).count();
    assert!(eventually(20, || logged("shows its screens no more") == 2).await);
    assert_eq!(logged("shows its screens to another computer"), 2);

    let mut third = hosts[0].connect().await;
    third
        .request("screens.watch", json!({"peer": id}))
        .await
        .unwrap();
    event(&mut third, "screens").await;
    drop(b);
    hosts[1].kill();
    assert_eq!(event(&mut third, "trouble").await["kind"], "lost");
    hosts[1].run();
    event(&mut third, "screens").await;
}

/// Asks the host for something as any program in a terminal can.
const ASK: &str = r#"param($pipe, $request, $out)
$name = $pipe -replace '^\\\\\.\\pipe\\', ''
$client = New-Object System.IO.Pipes.NamedPipeClientStream('.', $name, 'InOut')
$client.Connect(10000)
$body = [byte[]](,0 + [Text.Encoding]::UTF8.GetBytes((Get-Content -Raw -LiteralPath $request)))
$client.Write([BitConverter]::GetBytes([uint32]$body.Length), 0, 4)
$client.Write($body, 0, $body.Length)
$client.Flush()
$reader = New-Object System.IO.BinaryReader($client)
$size = $reader.ReadUInt32()
$text = [Text.Encoding]::UTF8.GetString($reader.ReadBytes($size), 1, $size - 1)
Set-Content -LiteralPath $out $text
"#;

#[tokio::test]
async fn no_program_in_a_terminal_and_no_phone_gets_the_screens() {
    let mut hosts = computers(2, |h| {
        h.claude_account(".claude");
        h.set_env("SHELLRUNNER_SCREENS", "fake");
        h.set_env("SHELLRUNNER_TRUST_CLAIMED", "0");
        h.set_env("SHELLRUNNER_TRUST_WINDOW", "1");
    });
    let b = hosts.pop().unwrap();
    let a = hosts.pop().unwrap();
    let mut ca = a.connect().await;
    let mut cb = b.connect().await;
    let id = join(&mut ca, &mut cb).await;
    let (_, tab) = workspace(&a, &mut ca).await;
    let script = a.work().join("ask.ps1");
    std::fs::write(&script, ASK).unwrap();
    let request = a.work().join("request.json");
    let watch = json!({"id": 7, "method": "screens.watch", "params": {"peer": id}});
    std::fs::write(&request, watch.to_string()).unwrap();
    let out = a.work().join("answer.json");
    let line = format!(
        "& '{}' '{}' '{}' '{}'",
        script.display(),
        a.endpoint(),
        request.display(),
        out.display()
    );
    type_line(&mut ca, &tab, &line).await;
    let read = || std::fs::read_to_string(&out).unwrap_or_default();
    assert!(eventually(60, || !read().trim().is_empty()).await);
    assert!(read().contains("Only the user opens this"), "{}", read());
    ca.request("screens.watch", watch["params"].clone())
        .await
        .unwrap();
    event(&mut ca, "screens").await;
}
