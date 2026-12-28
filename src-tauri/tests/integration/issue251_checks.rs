#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::json;
use std::time::Duration;

const URL: &str = "https://github.com/o/app/pull/7";

/// GitHub has one open pull request, whose newest commit `head` has the check `test`.
fn on_github(h: &Host, draft: bool, head: &str, conclusion: &str) {
    let pr = json!({"number": 7, "url": URL, "state": "OPEN", "isDraft": draft,
        "headRefOid": head, "isCrossRepository": false});
    std::fs::write(h.bin().join("gh-pr.json"), json!([pr]).to_string()).unwrap();
    let check = json!({"__typename": "CheckRun", "name": "test", "status": "COMPLETED",
        "conclusion": conclusion, "startedAt": "1",
        "detailsUrl": "https://github.com/o/app/actions/runs/1/job/22",
        "checkSuite": {"workflowRun": {"workflow": {"name": "CI"}}}});
    let open = json!({"number": 7, "mergeable": "MERGEABLE", "baseRefName": "main",
        "commits": {"nodes": [{"commit": {"oid": head, "checkSuites": {"nodes": []},
            "statusCheckRollup": {"contexts": {"nodes": [check]}}}}]},
        "earlier": {"nodes": []}});
    let answer = json!({"data": {"r0": {"defaultBranchRef": {"name": "main"},
        "b0": {"nodes": [pr]}, "o0": {"nodes": [open]}}}});
    std::fs::write(h.bin().join("gh-graphql.json"), answer.to_string()).unwrap();
}

fn told(h: &Host, head: &str) -> usize {
    let start = format!("needs you, at commit {head}.");
    h.prompt_context().matches(&start).count()
}

#[tokio::test]
async fn a_sleeping_agent_is_told_once_of_a_red_check_of_its_ready_pull_request() {
    let envs = [
        ("SHELLRUNNER_PULL_REQUEST_SECS", "1"),
        ("SHELLRUNNER_CHECKS_QUIET_SECS", "2"),
    ];
    let (mut h, mut c, repo) = host_with(&envs).await;
    let (_, mine) = workspace(&h, &mut c).await;
    let tab = handed_out(&h, &mut c, "Redden", &repo).await;
    on_github(&h, true, "aaa", "FAILURE");
    let result = json!({"summary": "It works.", "decided": "", "verified": "Ran it."});
    let said = h.tool(&tab, "finish_task", result);
    assert!(said.contains("Handed in"), "{said}");
    let sleeps = || {
        h.tool(&mine, "list_agents", json!({}))
            .contains("\"asleep\"")
    };
    assert!(eventually(60, sleeps).await, "never asleep");

    for (draft, head, conclusion) in [(false, "bbb", "SUCCESS"), (false, "ccc", "CANCELLED")] {
        on_github(&h, draft, head, conclusion);
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    assert!(
        !h.prompt_context().contains("needs you"),
        "woken for nothing"
    );
    assert!(sleeps());

    on_github(&h, false, "ddd", "FAILURE");
    assert!(
        eventually(60, || told(&h, "ddd") == 1).await,
        "{}",
        h.prompt_context()
    );
    let context = h.prompt_context();
    assert!(
        context.contains("gh run view --job 22 --log-failed -R o/app"),
        "{context}"
    );

    idle(&mut c, &tab).await;
    drop(c);
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert_eq!(told(&h, "ddd"), 1);
    let answers = state(&mut c).await["workspaces"].to_string();
    assert!(
        answers.contains(&format!("\"answersFor\":[\"{URL}\"]")),
        "{answers}"
    );
}
