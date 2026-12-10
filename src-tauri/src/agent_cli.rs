//! shellrunner's helper mode: `shellrunner-agent.exe agent <hook|mcp|install>`. Claude Code runs it as a
//! hook and as the stdio MCP server `shellrunner`; it finds its pane through SHELLRUNNER_PANE and the bus
//! through SHELLRUNNER_BUS, which shellrunner sets in every terminal (WSL passes them through WSLENV, so
//! agents in WSL use the same Windows program via /mnt/c).

use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;

use crate::bus::{self, format_messages, now, Bus, Message, PaneState};
use crate::codex;

/// Entry point of the helper mode; returns the exit code
pub fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("hook") => {
            // A hook must never get in Claude's way
            let _ = std::panic::catch_unwind(hook);
            0
        }
        Some("mcp") => {
            mcp();
            0
        }
        Some("install") => {
            for line in crate::install::install(None) {
                println!("{line}");
            }
            0
        }
        _ => {
            eprintln!("usage: shellrunner agent <hook|mcp|install>");
            2
        }
    }
}

/// This process's pane and bus, if it runs in a shellrunner terminal
fn here() -> Option<(Bus, String)> {
    let bus = std::env::var("SHELLRUNNER_BUS")
        .ok()
        .filter(|b| !b.is_empty());
    let pane = std::env::var("SHELLRUNNER_PANE")
        .ok()
        .filter(|p| bus::valid_id(p));
    if let (Some(bus), Some(pane)) = (bus, pane) {
        return Some((Bus::new(PathBuf::from(bus)), pane));
    }
    // The variables did not get through (Codex starts MCP servers with a few variables only):
    // find the pane whose shell this process runs under, in the app's and the dev build's bus
    let ancestors = bus::ancestors();
    ["bus", "bus-dev"].iter().find_map(|name| {
        let bus = Bus::new(bus::app_dir().join(name));
        let pane = bus.pane_of(&ancestors)?;
        Some((bus, pane))
    })
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

// ---------- Hook ----------

fn hook() {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return;
    }
    let Ok(data) = serde_json::from_str::<Value>(&input) else {
        return;
    };
    let Some((bus, pane)) = here() else { return };
    // A Claude started by the pane's Claude (claude -p from its Bash tool) inherits the pane's
    // variables; its session must not replace the agent's, take its messages or end it
    if bus.nested_claude(&pane, &bus::ancestors()) == Some(true) {
        return;
    }
    let event = data["hook_event_name"].as_str().unwrap_or("");
    let mut st = bus.pane(&pane).unwrap_or_default();
    let session = data["session_id"].as_str().map(str::to_owned);
    if session.is_some() && st.session_id != session {
        st.note = None;
    }
    st.pane = pane.clone();
    st.session_id = session.or(st.session_id);
    st.cwd = data["cwd"].as_str().map(str::to_owned).or(st.cwd);
    st.transcript = data["transcript_path"]
        .as_str()
        .map(str::to_owned)
        .or(st.transcript);
    st.account = env("CLAUDE_CONFIG_DIR");
    st.distro = env("WSL_DISTRO_NAME");
    st.kind = None;
    st.at = now();

    let mut out: Option<Value> = None;
    let context = |name: &str, msgs: &[Message]| json!({"hookSpecificOutput": {"hookEventName": name, "additionalContext": format_messages(msgs)}});
    match event {
        "SessionStart" => {
            st.status = "idle".into();
            let msgs = bus.take_messages(&pane);
            if !msgs.is_empty() {
                out = Some(context(event, &msgs));
            }
        }
        "UserPromptSubmit" => {
            st.status = "working".into();
            st.last_prompt = data["prompt"].as_str().map(|p| truncate(p, 300));
            let msgs = bus.take_messages(&pane);
            if !msgs.is_empty() {
                out = Some(context(event, &msgs));
            }
        }
        "Stop" => {
            let msgs = if data["stop_hook_active"].as_bool() == Some(true) {
                Vec::new()
            } else {
                bus.take_messages(&pane)
            };
            if msgs.is_empty() {
                st.status = "idle".into();
            } else {
                // Messages that came in during the turn keep the agent going
                st.status = "working".into();
                out = Some(json!({"decision": "block", "reason": format_messages(&msgs)}));
            }
        }
        "StopFailure" => {
            st.status = "idle".into();
            let error = data["error"].as_str().unwrap_or("");
            if error.contains("rate_limit") {
                st.status = "limit".into();
                let mut ev = serde_json::to_value(&st).unwrap_or_default();
                ev["type"] = json!("limit");
                ev["details"] = json!(truncate(&data["error_details"].to_string(), 500));
                let _ = bus.event(&ev);
            }
        }
        "SessionEnd" => st.status = "ended".into(),
        _ => {}
    }
    let _ = bus.save_pane(&st);
    if let Some(out) = out {
        println!("{out}");
    }
}

// ---------- MCP server ----------

const INSTRUCTIONS: &str = "You run in shellrunner next to other agents (Claude Code, possibly on other \
Claude accounts, and Codex), in this and other workspaces. Use these tools to see who works on what \
(workspace, project), send them context or questions, and read their transcripts. Messages to you \
arrive by themselves; answer with send_message. When your \
account reaches its usage limit, shellrunner resumes this session on another account by itself. With \
codex_start you can give a task to a Codex agent (OpenAI), for example to generate images, and use \
its result.";

fn agent_tools() -> Value {
    json!([
        {
            "name": "list_agents",
            "description": "Lists the agents running in shellrunner, in all workspaces: you (this agent: id, workspace, account) and the others with id, kind (claude or codex), workspace and tab (as the user names them in shellrunner), project (git repository), folder, account, status (working, idle, limit) and their last prompt.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "send_message",
            "description": "Sends a message to another agent (id or workspace name from list_agents) or to all of them, Codex agents included. A working Claude gets it at the end of its turn; an idle one is woken up right away unless the user is typing in its pane (then it gets it with the next prompt). Codex gets it typed into its pane. Put everything the receiver needs into the message: it does not see your conversation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "to": {"type": "string", "description": "Agent id or workspace name from list_agents, or \"all\""},
                    "message": {"type": "string"}
                },
                "required": ["to", "message"]
            }
        },
        {
            "name": "read_messages",
            "description": "Returns messages other agents sent you that were not delivered yet.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "read_agent_transcript",
            "description": "Reads the last messages of another agent's conversation, to learn what it did and found without asking it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent": {"type": "string", "description": "Agent id from list_agents"},
                    "last": {"type": "integer", "description": "How many messages (default 10, at most 50)"}
                },
                "required": ["agent"]
            }
        },
        {
            "name": "hand_over",
            "description": "Continues this conversation on another account: once your turn ends, shellrunner stops this Claude and resumes the same session on the account with the most room, or on the named account. A Codex account gets the task with a pointer to this transcript instead (Codex cannot resume Claude sessions). Use it when your account is close to its usage limit. End your turn right after calling it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "note": {"type": "string", "description": "What to do next, for the agent that takes over"},
                    "account": {"type": "string", "description": "Optional: name of the account to continue on, e.g. \"Claude 2\" or \"Codex\""}
                }
            }
        }
    ])
}

fn codex_tools() -> Value {
    json!([
        {
            "name": "codex_start",
            "description": "Starts a Codex agent (OpenAI Codex CLI, non-interactive) on a task in the background and returns a job id. Good for things Codex does well, like generating or editing images. Codex works in the given folder (default: yours) and can write files there. Describe the task completely, including where to save results. You get a message when it is done; then call codex_result.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task": {"type": "string", "description": "Complete instructions for Codex"},
                    "folder": {"type": "string", "description": "Working folder (default: your current folder)"},
                    "account": {"type": "string", "description": "Optional: Codex account, e.g. \"Codex\" or \"Codex work\""},
                    "model": {"type": "string", "description": "Optional: Codex model"}
                },
                "required": ["task"]
            }
        },
        {
            "name": "codex_result",
            "description": "Status and result of a Codex job: its final message and the images it generated (file paths).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job": {"type": "string", "description": "Job id from codex_start"},
                    "wait": {"type": "integer", "description": "Seconds to wait for the job to finish (default 0, at most 600)"}
                },
                "required": ["job"]
            }
        }
    ])
}

fn tools(in_shellrunner: bool) -> Value {
    let mut list: Vec<Value> = Vec::new();
    if in_shellrunner {
        list.extend(agent_tools().as_array().cloned().unwrap_or_default());
    }
    if codex::codex_exe().is_some() {
        list.extend(codex_tools().as_array().cloned().unwrap_or_default());
    }
    Value::Array(list)
}

/// Codex has no hooks: while its MCP server runs, the pane counts as a Codex agent
fn register_codex(bus: &Bus, pane: &str) -> bool {
    let current = bus.pane(pane);
    // Never take over a pane whose Claude is alive (e.g. a Codex job it started)
    if current
        .as_ref()
        .is_some_and(|p| p.kind.is_none() && p.status != "ended")
    {
        return false;
    }
    let st = PaneState {
        pane: pane.to_string(),
        kind: Some("codex".into()),
        status: "idle".into(),
        cwd: std::env::current_dir()
            .ok()
            .map(|d| d.to_string_lossy().into_owned()),
        account: env("CODEX_HOME"),
        distro: env("WSL_DISTRO_NAME"),
        at: now(),
        ..Default::default()
    };
    bus.save_pane(&st).is_ok()
}

fn mcp() {
    let here = here();
    let mut codex_pane = false;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        if id.is_null() {
            continue; // notification
        }
        let params = req.get("params").cloned().unwrap_or(json!({}));
        let method = req["method"].as_str().unwrap_or("");
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let client = params["clientInfo"]["name"].as_str().unwrap_or("");
                if let (true, Some((bus, pane))) = (client.contains("codex"), here.as_ref()) {
                    codex_pane = register_codex(bus, pane);
                }
                Ok(json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "shellrunner", "version": env!("CARGO_PKG_VERSION")},
                "instructions": if here.is_some() { INSTRUCTIONS } else { "" }
                }))
            }
            "tools/list" => Ok(json!({"tools": tools(here.is_some())})),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                Ok(match call_tool(here.as_ref(), name, &args) {
                    Ok(text) => json!({"content": [{"type": "text", "text": text}]}),
                    Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
                })
            }
            "ping" => Ok(json!({})),
            _ => Err((-32601, format!("Unknown method {method}"))),
        };
        let resp = match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message)) => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
            }
        };
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
    // Codex ended (its MCP server's stdin closed)
    if let (true, Some((bus, pane))) = (codex_pane, here.as_ref()) {
        if let Some(mut st) = bus
            .pane(pane)
            .filter(|p| p.kind.as_deref() == Some("codex"))
        {
            st.status = "ended".into();
            let _ = bus.save_pane(&st);
        }
    }
}

fn tilde(path: &str) -> String {
    for home in [
        env("HOME"),
        dirs::home_dir().map(|h| h.to_string_lossy().into_owned()),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(rest) = path.strip_prefix(&home) {
            if rest.is_empty() || rest.starts_with(['/', '\\']) {
                return format!("~{rest}");
            }
        }
    }
    path.to_string()
}

fn call_tool(here: Option<&(Bus, String)>, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "codex_start" => {
            let task = args["task"].as_str().unwrap_or("").trim();
            if task.is_empty() {
                return Err("The task is empty.".into());
            }
            let distro = env("WSL_DISTRO_NAME");
            let folder = match args["folder"].as_str().filter(|f| !f.trim().is_empty()) {
                Some(f) => crate::pty::windows_path(f, distro.as_deref()),
                None => std::env::current_dir().map_err(|e| e.to_string())?,
            };
            let notify = here.map(|(b, p)| (b.dir.clone(), p.clone()));
            let id = codex::start_job(
                task,
                &folder,
                args["account"].as_str(),
                args["model"].as_str(),
                notify,
            )?;
            return Ok(format!(
                "Codex job {id} started in {}. You get a message when it is done; then call codex_result.",
                folder.display()
            ));
        }
        "codex_result" => {
            let job = args["job"].as_str().unwrap_or("");
            let wait = args["wait"].as_u64().unwrap_or(0).min(600);
            return codex::job_result(job, wait, env("WSL_DISTRO_NAME").is_some());
        }
        _ => {}
    }

    let (bus, me) = here.ok_or("This Claude Code does not run in a shellrunner terminal.")?;
    let others: Vec<PaneState> = bus.agents().into_iter().filter(|a| a.pane != *me).collect();
    let mine = bus.pane(me).unwrap_or_default();
    let names = bus.names();
    let workspace = |a: &PaneState| names.get(&a.pane).map(|n| n.workspace.clone());
    // By id, or by workspace name when that names exactly one agent
    let find = |id: &str| -> Result<&PaneState, String> {
        if let Some(a) = others.iter().find(|a| a.pane == id) {
            return Ok(a);
        }
        let by_ws: Vec<&PaneState> = others
            .iter()
            .filter(|a| workspace(a).is_some_and(|w| w.eq_ignore_ascii_case(id.trim())))
            .collect();
        match by_ws.as_slice() {
            [one] => Ok(one),
            [] => Err(format!("No agent {id:?}. See list_agents.")),
            many => Err(format!(
                "Workspace {id:?} has several agents: {}. Use an id.",
                many.iter()
                    .map(|a| a.pane.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    };

    match name {
        "list_agents" => {
            let describe = |a: &PaneState| {
                let n = names.get(&a.pane).cloned().unwrap_or_default();
                let codex = a.kind.as_deref() == Some("codex");
                let account = if codex {
                    bus::account_name(Some(a.account.as_deref().unwrap_or(".codex")))
                } else {
                    bus::account_name(a.account.as_deref())
                };
                json!({
                    "id": a.pane,
                    "kind": if codex { "codex" } else { "claude" },
                    "workspace": n.workspace,
                    "tab": n.tab,
                    "project": a.cwd.as_deref().and_then(|c| project(c, a.distro.as_deref())),
                    "folder": a.cwd.as_deref().map(tilde),
                    "account": account,
                    "status": a.status,
                    "last_prompt": a.last_prompt,
                })
            };
            // The caller too, so an agent knows its own id, workspace and account
            let mut you = mine.clone();
            you.pane = me.clone();
            if you.kind.is_none() && you.account.is_none() {
                you.account = env("CLAUDE_CONFIG_DIR");
            }
            let mut you = describe(&you);
            if let Some(o) = you.as_object_mut() {
                o.remove("status");
                o.remove("last_prompt");
            }
            let others: Vec<Value> = others.iter().map(describe).collect();
            serde_json::to_string_pretty(&json!({"you": you, "others": others}))
                .map_err(|e| e.to_string())
        }
        "send_message" => {
            let to = args["to"].as_str().unwrap_or("");
            let text = args["message"].as_str().unwrap_or("").trim();
            if text.is_empty() {
                return Err("The message is empty.".into());
            }
            let targets: Vec<&PaneState> = if to == "all" {
                others.iter().collect()
            } else {
                vec![find(to)?]
            };
            if targets.is_empty() {
                return Err("No other agents run in shellrunner right now.".into());
            }
            let msg = Message {
                from: me.clone(),
                // A Codex agent on the default home has no CODEX_HOME: it is still "Codex"
                from_account: if mine.kind.as_deref() == Some("codex") {
                    bus::account_name(Some(mine.account.as_deref().unwrap_or(".codex")))
                } else {
                    bus::account_name(
                        mine.account
                            .as_deref()
                            .or(env("CLAUDE_CONFIG_DIR").as_deref()),
                    )
                },
                from_folder: tilde(
                    &mine
                        .cwd
                        .clone()
                        .or_else(|| {
                            std::env::current_dir()
                                .ok()
                                .map(|d| d.to_string_lossy().into_owned())
                        })
                        .unwrap_or_default(),
                ),
                text: text.to_string(),
                at: now(),
            };
            for a in &targets {
                bus.send(&a.pane, &msg).map_err(|e| e.to_string())?;
            }
            let sent: Vec<String> = targets
                .iter()
                .map(|a| match workspace(a) {
                    Some(w) if !w.is_empty() => format!("{} ({w})", a.pane),
                    _ => a.pane.clone(),
                })
                .collect();
            Ok(format!(
                "Sent to {}. Idle agents are woken up right away (unless the user is typing in their pane), working ones get it at the end of their turn. Answers arrive as messages to you.",
                sent.join(", ")
            ))
        }
        "read_messages" => {
            let msgs = bus.take_messages(me);
            Ok(if msgs.is_empty() {
                "No new messages.".into()
            } else {
                format_messages(&msgs)
            })
        }
        "read_agent_transcript" => {
            let a = find(args["agent"].as_str().unwrap_or(""))?;
            let last = args["last"].as_u64().unwrap_or(10).clamp(1, 50) as usize;
            let path = a.transcript.as_deref().ok_or("No transcript yet.")?;
            Ok(transcript_tail(
                &crate::pty::windows_path(path, a.distro.as_deref()),
                last,
            ))
        }
        "hand_over" => {
            if mine.session_id.is_none() {
                return Err(
                    "shellrunner does not know this session yet; send a prompt first.".into(),
                );
            }
            let mut st = mine.clone();
            st.note = args["note"]
                .as_str()
                .map(|n| truncate(n, 2000))
                .filter(|n| !n.is_empty());
            bus.save_pane(&st).map_err(|e| e.to_string())?;
            let mut ev = serde_json::to_value(&st).map_err(|e| e.to_string())?;
            ev["type"] = json!("handover");
            ev["target"] = json!(args["account"].as_str().unwrap_or(""));
            bus.event(&ev).map_err(|e| e.to_string())?;
            Ok(
                "Handover requested. End your turn now; shellrunner continues on another account."
                    .into(),
            )
        }
        _ => Err(format!("Unknown tool {name}")),
    }
}

/// Name of the git repository a folder belongs to (the folder's own name outside a repository)
fn project(cwd: &str, distro: Option<&str>) -> Option<String> {
    let start = crate::pty::windows_path(cwd, distro);
    let mut dir = start.as_path();
    loop {
        if dir.join(".git").exists() {
            return dir.file_name().map(|n| n.to_string_lossy().into_owned());
        }
        match dir.parent() {
            Some(p) => dir = p,
            None => break,
        }
    }
    start.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// The last `last` user and assistant messages of a Claude Code transcript (JSONL)
pub fn transcript_tail(path: &std::path::Path, last: usize) -> String {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return "Transcript not found.".into();
    };
    let size = f.seek(SeekFrom::End(0)).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(size.saturating_sub(4_000_000)));
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let Ok(e) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = e["type"].as_str().unwrap_or("");
        if !matches!(kind, "user" | "assistant") || e["isMeta"].as_bool() == Some(true) {
            continue;
        }
        let content = &e["message"]["content"];
        let body = match content {
            Value::String(s) => s.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        let body = body.trim();
        if !body.is_empty() {
            out.push(format!("[{kind}] {}", truncate(body, 3000)));
        }
    }
    if out.is_empty() {
        return "No messages yet.".into();
    }
    out[out.len().saturating_sub(last)..].join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_tail_keeps_text_only() {
        let path = std::env::temp_dir().join(format!("shellrunner-tail-{}.jsonl", bus::unique()));
        std::fs::write(
            &path,
            [
                r#"{"type":"user","message":{"content":"first"}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use"},{"type":"text","text":"second"}]}}"#,
                r#"{"type":"user","isMeta":true,"message":{"content":"meta"}}"#,
                r#"{"type":"summary"}"#,
                r#"{"type":"user","message":{"content":"third"}}"#,
            ]
            .join("\n"),
        )
        .unwrap();
        assert_eq!(
            transcript_tail(&path, 2),
            "[assistant] second\n\n[user] third"
        );
        let _ = std::fs::remove_file(path);
    }
}
