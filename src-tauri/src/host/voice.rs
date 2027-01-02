//! Voice conversations of the agents' own programs, started and ended through their terminals.
//! What one does is read from the screen, so that one the user began there shows as well.

use serde_json::{json, Value};

use super::agents::account_of_kind;
use super::Core;
use crate::bus;
use crate::voice::{self, Act};

/// Seconds between a command and its Enter; sooner it counts as a new line or picks a suggestion.
const ENTER_AFTER: f64 = 1.3;
/// Seconds after which an Enter that left the command in the input is given again, and how often.
const AGAIN_AFTER: f64 = 1.5;
const AGAIN: u8 = 3;
/// Seconds a program has for what it was told. Connecting takes the longest.
const STARTS_WITHIN: f64 = 30.0;
const DONE_WITHIN: f64 = 8.0;
/// Seconds an account that has no voice conversations is not offered one.
const NONE_FOR: f64 = 24.0 * 3600.0;

struct Wish {
    act: Act,
    since: f64,
    typed: Option<f64>,
    entered: Option<f64>,
    tries: u8,
    /// It was muted while the command that ends it had to wait.
    hushed: bool,
    /// Until when a conversation that is still being started is waited for to end it.
    comes_until: f64,
    /// What the screen said about voice before.
    was: Vec<String>,
}

impl Wish {
    fn new(act: Act, now: f64) -> Wish {
        Wish {
            act,
            since: now,
            typed: None,
            entered: None,
            tries: 0,
            hushed: false,
            comes_until: 0.0,
            was: Vec::new(),
        }
    }
}

/// The voice conversation of one terminal.
#[derive(Default)]
pub(super) struct Talk {
    state: Option<&'static str>,
    wish: Option<Wish>,
    /// When it was asked for, or first seen where the user began it in the terminal.
    since: f64,
    /// The screen changed since it was last read.
    pub(super) look: bool,
    was: Vec<String>,
}

impl Talk {
    pub(super) fn is_on(&self) -> bool {
        self.state.is_some() || self.wish.is_some()
    }

    /// Whether a command stands in the input and waits for its Enter.
    pub(super) fn is_typing(&self) -> bool {
        let wish = self.wish.as_ref();
        wish.is_some_and(|w| w.typed.is_some() && w.entered.is_none())
    }

    fn ends(&self) -> bool {
        self.wish.as_ref().is_some_and(|w| w.act == Act::Stop)
    }
}

impl Core {
    /// Starts, mutes or ends the voice conversation of a chat. Only one runs at a time, as they
    /// share the microphone.
    pub(super) fn chat_voice(&mut self, p: &Value) -> Result<Value, String> {
        let tab = p["tab"].as_str().ok_or("tab is missing")?.to_string();
        let act = p["act"].as_str().and_then(Act::named);
        let act = act.ok_or("act is start, mute, unmute or stop")?;
        let kind = self.chat_kind(&tab).ok_or("No agent runs in this chat")?;
        if voice::command(&kind, act).is_none() {
            return Err("This program has no voice conversations".into());
        }
        let now = bus::now();
        if act == Act::Start {
            if self.voiceless_accounts().contains(&self.account_of(&tab)) {
                return Err("This account has no voice conversations".into());
            }
            if let Some(why) = self.cannot_send(&tab) {
                return Err(why.into());
            }
            self.wake_sleeper(&tab);
            for (_, other) in self.terms.iter_mut().filter(|(id, _)| **id != tab) {
                let on = other.voice.is_on() && !other.voice.ends();
                if on {
                    other.voice.stop(now);
                }
            }
        }
        let term = self.terms.get_mut(&tab).ok_or("This chat is asleep")?;
        let talk = &mut term.voice;
        match act {
            Act::Stop => talk.stop(now),
            Act::Start if talk.is_on() && !talk.ends() => {}
            _ => {
                if act == Act::Start {
                    talk.since = now;
                }
                talk.wish = Some(Wish::new(act, now));
            }
        }
        self.state_dirty = true;
        Ok(Value::Null)
    }

    /// The account its program runs on. One started by hand may run on another than its workspace.
    fn account_of(&self, tab: &str) -> String {
        let agent = self.layout.tabs.get(tab).and_then(|t| t.agent.as_ref());
        agent.map_or_else(String::new, |a| {
            account_of_kind(Some(&a.kind), a.config_dir.as_deref())
        })
    }

    /// The accounts whose programs said that they have no voice conversations.
    pub(super) fn voiceless_accounts(&self) -> Vec<String> {
        let now = bus::now();
        let lately = self
            .voiceless
            .iter()
            .filter(|(_, at)| now - **at < NONE_FOR);
        let mut ids: Vec<String> = lately.map(|(id, _)| id.clone()).collect();
        ids.sort();
        ids
    }

    /// What the voice conversation of a terminal does: waiting for its agent to be free,
    /// connecting, listening, speaking, muted or live.
    pub(super) fn voice_of(&self, tab: &str) -> Option<&'static str> {
        let term = self.terms.get(tab)?;
        let talk = &term.voice;
        let starts = talk.wish.as_ref().filter(|w| w.act == Act::Start);
        match starts {
            Some(w) if talk.state.is_none() => {
                let waits = w.typed.is_none() && term.busy();
                Some(if waits { "waiting" } else { "connecting" })
            }
            _ => talk.state,
        }
    }

    /// What the clients get to know of it.
    pub(super) fn voice_state(&self, tab: &str) -> Option<Value> {
        let does = self.voice_of(tab)?;
        Some(json!({"does": does, "since": self.terms.get(tab)?.voice.since}))
    }

    /// Reads what the running conversations do and carries out what the user asked of them.
    pub(super) fn follow_voices(&mut self) {
        let now = bus::now();
        let due = self
            .terms
            .iter()
            .filter(|(_, t)| t.voice.look || t.voice.wish.is_some());
        let due: Vec<String> = due.map(|(tab, _)| tab.clone()).collect();
        for tab in due {
            let kind = self.chat_kind(&tab).unwrap_or_default();
            let Some(term) = self.terms.get_mut(&tab) else {
                continue;
            };
            let rows = term.screen.rows_text();
            let shown = voice::shown(&kind, &rows);
            let talk = &mut term.voice;
            talk.look = false;
            let before = std::mem::replace(&mut talk.state, shown);
            self.state_dirty |= before != shown;
            if before.is_none() && talk.wish.is_none() {
                talk.since = now;
            }
            if let Some(mut wish) = talk.wish.take() {
                match self.step_voice(&tab, &kind, &mut wish, &rows, now) {
                    Ok(true) => self.state_dirty = true,
                    Ok(false) => {
                        if let Some(term) = self.terms.get_mut(&tab) {
                            term.voice.wish = Some(wish);
                        }
                    }
                    Err(why) => self.voice_failed(&tab, &kind, &why),
                }
            } else if before.is_some() && shown.is_none() {
                let was = std::mem::take(&mut talk.was);
                let new = voice::remarks(&kind, &rows);
                if let Some(why) = new.iter().rev().find(|r| !was.contains(r)) {
                    self.tell_chat(&tab, why);
                }
            } else if shown.is_some() {
                talk.was = voice::remarks(&kind, &rows);
            }
        }
    }

    /// Goes one step towards what was asked and tells whether it is done.
    fn step_voice(
        &mut self,
        tab: &str,
        kind: &str,
        wish: &mut Wish,
        rows: &str,
        now: f64,
    ) -> Result<bool, String> {
        let shown = voice::shown(kind, rows);
        if wish.act.is_done(shown) && now >= wish.comes_until {
            return Ok(true);
        }
        if wish.act != Act::Start && shown.is_none() {
            return Ok(wish.act != Act::Stop);
        }
        let Some(typed) = wish.typed else {
            let others = self.terms.iter().any(|(id, t)| id != tab && t.voice.ends());
            let term = self.terms.get(tab);
            let rests = term.is_some_and(|t| !t.busy() && t.screen.input_empty() != Some(false));
            let free = rests && self.takes_message(tab);
            let (line, keys) = (
                voice::command(kind, wish.act),
                voice::keys(kind, rows, wish.act),
            );
            let Some(term) = self.terms.get_mut(tab) else {
                return Ok(true);
            };
            match (line, keys) {
                (Some(line), _) if free && !(wish.act == Act::Start && others) => {
                    wish.was = voice::remarks(kind, rows);
                    wish.typed = Some(now);
                    term.write(line);
                }
                (_, Some(keys)) => {
                    term.write(&keys);
                    (wish.typed, wish.entered, wish.tries) = (Some(now), Some(now), AGAIN);
                }
                _ if wish.act == Act::Start => {}
                _ if now - wish.since > DONE_WITHIN => {
                    let muted =
                        ["", " Its microphone is off."][usize::from(shown == Some("muted"))];
                    return Err(format!(
                        "Something in its terminal is in the way. End the voice conversation there.{muted}"
                    ));
                }
                // Until it can be told to end, at least nobody is heard any more.
                _ if wish.act == Act::Stop && shown != Some("muted") && !wish.hushed => {
                    if let Some(mute) = voice::keys(kind, rows, Act::Mute) {
                        term.write(&mute);
                        wish.hushed = true;
                    }
                }
                _ => {}
            }
            return Ok(false);
        };
        let Some(entered) = wish.entered else {
            if now - typed >= ENTER_AFTER {
                self.enter_voice(tab, now);
                wish.entered = Some(now);
            }
            return Ok(false);
        };
        let left = voice::command(kind, wish.act).is_some_and(|line| {
            let term = self.terms.get(tab);
            let held = term.is_some_and(|t| t.screen.input_empty() == Some(false));
            held && rows.contains(line)
        });
        if left && wish.tries < AGAIN && now - entered >= AGAIN_AFTER {
            self.enter_voice(tab, now);
            (wish.entered, wish.tries) = (Some(now), wish.tries + 1);
            return Ok(false);
        }
        if wish.act == Act::Start && shown.is_none() {
            let new = voice::remarks(kind, rows);
            if let Some(why) = new.into_iter().rev().find(|r| !wish.was.contains(r)) {
                return Err(why);
            }
        }
        let within = match wish.act {
            Act::Start => STARTS_WITHIN,
            _ => DONE_WITHIN,
        };
        if now - entered > within {
            return Err(String::new());
        }
        Ok(false)
    }

    fn enter_voice(&mut self, tab: &str, now: f64) {
        if let Some(term) = self.terms.get_mut(tab) {
            term.write("\r");
            term.input.typed("\r", now);
        }
    }

    fn voice_failed(&mut self, tab: &str, kind: &str, why: &str) {
        self.state_dirty = true;
        let program = match kind {
            "claude" => "Claude Code",
            other => super::agents::agent_name(other),
        };
        let text = if voice::has_none(why) {
            let account = self.account_of(tab);
            let name = self.settings.name_of(&account);
            self.voiceless.insert(account, bus::now());
            format!(
                "{program} has no voice conversations on {name}. Another account may have them."
            )
        } else if !why.is_empty() {
            why.to_string()
        } else if kind == "codex" && cfg!(windows) {
            "Codex did not do that in time. If Windows asks whether its voice program may use the network, allow it and try again.".into()
        } else {
            format!("{program} did not do that in time. Its terminal shows why.")
        };
        self.tell_chat(tab, &text);
    }
}

impl Talk {
    /// Ends the conversation, or keeps one from starting that was not begun yet.
    fn stop(&mut self, now: f64) {
        let begun = self.wish.as_ref().filter(|w| w.act == Act::Start);
        let begun = begun.is_some_and(|w| w.typed.is_some());
        if self.state.is_none() && !begun {
            self.wish = None;
            return;
        }
        let mut wish = Wish::new(Act::Stop, now);
        if self.state.is_none() {
            wish.comes_until = now + DONE_WITHIN;
        }
        self.wish = Some(wish);
    }
}

#[cfg(test)]
mod tests {
    use super::super::codex_flow::{Stage, TAB};
    use super::*;

    const RULE: &str = "────────────────────";

    /// A screen of Claude Code with something above and in its input and in its footer.
    fn show(s: &mut Stage, said: &str, input: &str, footer: &str) {
        let screen = format!("\x1b[2J\x1b[H{said}\r\n{RULE}\r\n❯ {input}\r\n{RULE}\r\n  ⏵⏵ auto mode on  {footer}\r\n");
        s.core.output(TAB, screen.as_bytes());
    }

    fn stage() -> Stage {
        let mut s = Stage::new(&[".claude"]);
        s.app = "claude";
        let tab = s.core.layout.tabs.get_mut(TAB).unwrap();
        tab.account = ".claude".into();
        tab.agent = Some(crate::model::Agent {
            kind: "claude".into(),
            ..Default::default()
        });
        s.put(Some("claude"), "idle");
        s.core.terms.get_mut(TAB).unwrap().started = 0.0;
        show(&mut s, "", "", "");
        s
    }

    fn typed(s: &Stage) -> String {
        s.term().written.borrow().clone()
    }

    fn ask(s: &mut Stage, act: &str) -> Result<Value, String> {
        s.core.chat_voice(&json!({"tab": TAB, "act": act}))
    }

    /// Lets the command that was typed be old enough for the next step.
    fn later(s: &mut Stage, secs: f64) {
        let wish = &mut s.core.terms.get_mut(TAB).unwrap().voice.wish;
        let wish = wish.as_mut().unwrap();
        wish.since -= secs;
        for at in [&mut wish.typed, &mut wish.entered].into_iter().flatten() {
            *at -= secs;
        }
    }

    #[test]
    fn a_conversation_is_started_muted_and_ended_from_outside() {
        let mut s = stage();
        ask(&mut s, "start").unwrap();
        assert_eq!(s.core.voice_of(TAB), Some("connecting"));
        s.core.follow_voices();
        assert_eq!(typed(&s), "/voice call");
        assert!(
            !s.core.takes_message(TAB),
            "a message would join the command"
        );
        show(&mut s, "", "/voice call", "");
        later(&mut s, 1.4);
        s.core.follow_voices();
        later(&mut s, 1.6);
        s.core.follow_voices();
        assert_eq!(
            typed(&s),
            "/voice call\r\r",
            "an Enter that was lost is given again"
        );

        let on = "✔ Call · listening · ctrl+x m to mute · ctrl+x h to hang up";
        show(&mut s, "", "", on);
        s.core.follow_voices();
        assert_eq!(s.core.voice_of(TAB), Some("listening"));
        assert!(!s.core.is_resting(TAB), "it does not go to sleep meanwhile");

        s.term().written.borrow_mut().clear();
        show(&mut s, "", "a draft", on);
        ask(&mut s, "mute").unwrap();
        s.core.follow_voices();
        assert_eq!(typed(&s), "\u{18}m", "a draft stays as it is");
        show(
            &mut s,
            "",
            "",
            "◯ Call muted · ctrl+x m to unmute · ctrl+x h to hang up",
        );
        s.core.follow_voices();
        assert_eq!(s.core.voice_of(TAB), Some("muted"));

        s.term().written.borrow_mut().clear();
        ask(&mut s, "stop").unwrap();
        s.core.follow_voices();
        assert_eq!(typed(&s), "/voice hangup");
        show(&mut s, "", "", "");
        s.core.follow_voices();
        assert_eq!(s.core.voice_of(TAB), None);
        assert!(!s.term().voice.is_on());
    }

    #[test]
    fn a_conversation_that_cannot_be_ended_yet_is_muted() {
        let mut s = stage();
        s.core
            .layout
            .tabs
            .get_mut(TAB)
            .unwrap()
            .agent
            .as_mut()
            .unwrap()
            .kind = "codex".into();
        let menu = |row: &str| {
            format!("\x1b[2J\x1b[H› Watch now\r\n  Don't ask again\r\n{RULE}\r\n voice {row}\r\n")
        };
        let on = menu("● listening     f9 mute     /voice stop    mic");
        s.core.output(TAB, on.as_bytes());
        s.core.follow_voices();
        ask(&mut s, "stop").unwrap();
        s.core.follow_voices();
        s.core.follow_voices();
        assert_eq!(typed(&s), "\x1b[20~");
        let off = menu("◌ muted     f9 unmute   /voice stop    mic");
        s.core.output(TAB, off.as_bytes());
        later(&mut s, 9.0);
        s.core.follow_voices();
        assert_eq!(
            s.core.voice_of(TAB),
            Some("muted"),
            "it still runs, and says so"
        );
        assert!(s.term().voice.wish.is_none());
    }

    #[test]
    fn an_account_without_conversations_is_not_asked_again() {
        let mut s = stage();
        ask(&mut s, "start").unwrap();
        s.core.follow_voices();
        later(&mut s, 1.4);
        s.core.follow_voices();
        let none = "❯ /voice call\r\n  ⎿  Unknown mode: \"call\". Use hold, tap, or off.";
        show(&mut s, none, "", "");
        s.core.follow_voices();
        assert_eq!(s.core.voice_of(TAB), None);
        assert_eq!(s.core.voiceless_accounts(), [".claude"]);
        assert!(ask(&mut s, "start").is_err());
    }

    #[test]
    fn a_conversation_waits_for_a_busy_agent_and_can_be_called_off() {
        let mut s = stage();
        s.core.terms.get_mut(TAB).unwrap().status = "working".into();
        ask(&mut s, "start").unwrap();
        s.core.follow_voices();
        assert_eq!(s.core.voice_of(TAB), Some("waiting"));
        assert_eq!(typed(&s), "");
        ask(&mut s, "stop").unwrap();
        assert!(!s.term().voice.is_on());

        show(&mut s, "", "unsent", "");
        s.core.terms.get_mut(TAB).unwrap().status.clear();
        assert!(
            ask(&mut s, "start").is_err(),
            "text of the user stays alone"
        );
    }
}
