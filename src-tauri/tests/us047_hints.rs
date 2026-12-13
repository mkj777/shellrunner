#![cfg(windows)]

mod common;

use common::*;
use serde_json::json;

#[tokio::test]
async fn a_missing_powershell_7_is_named_with_the_command_that_installs_it() {
    let mut h = Host::dirs().env("SHELLRUNNER_PWSH", "missing");
    h.run();
    let mut c = h.connect().await;
    let setup = c.request("setup.status", json!({})).await.unwrap();
    let found = setup["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "PowerShell 7")
        .unwrap();
    assert_eq!(found["found"], false);
    assert_eq!(found["install"], "winget install Microsoft.PowerShell");
}
