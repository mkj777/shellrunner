#![cfg(windows)]

mod common;

use common::*;
use serde_json::json;
use windows_sys::Win32::System::Power::{
    CallNtPowerInformation, SystemExecutionState, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};

/// What anything on this computer holds awake right now.
fn held() -> bool {
    let mut state = 0u32;
    let size = std::mem::size_of::<u32>() as u32;
    let out = (&mut state as *mut u32).cast();
    let status =
        unsafe { CallNtPowerInformation(SystemExecutionState, std::ptr::null(), 0, out, size) };
    assert_eq!(status, 0);
    let wanted = ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED;
    state & wanted == wanted
}

#[tokio::test]
async fn the_switch_holds_system_and_screen_awake_and_outlives_the_host() {
    let mut h = Host::start();
    let mut c = h.connect().await;
    c.request("awake.set", json!({"on": true})).await.unwrap();
    assert!(held());
    h.kill();
    h.run();
    let mut c = h.connect().await;
    let state = c.request("state", json!({})).await.unwrap();
    assert_eq!(state["settings"]["awake"], true);
    assert!(held());
    c.request("awake.set", json!({"on": false})).await.unwrap();
    let state = c.request("state", json!({})).await.unwrap();
    assert_eq!(state["settings"]["awake"], false);
}
