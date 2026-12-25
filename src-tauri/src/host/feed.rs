//! The screens of another computer: shown there, and brought here for shellrunner's window.

use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use super::Core;
use crate::proto::Frame;

/// What a connection that watches screens hangs on. Dropping it ends the capture, or the link to
/// the computer that captures.
pub(super) enum Feed {
    #[cfg(windows)]
    Shows(crate::screens::Watch),
    Brings {
        shown: UnboundedSender<Value>,
        link: tokio::task::JoinHandle<()>,
    },
}

impl Drop for Feed {
    fn drop(&mut self) {
        match self {
            #[cfg(windows)]
            Feed::Shows(_) => {}
            Feed::Brings { link, .. } => link.abort(),
        }
    }
}

impl Core {
    /// `screens.watch` starts a feed on this connection, `screens.next` says that a picture was
    /// shown and gets no answer.
    pub(super) fn screens(&mut self, client: u64, message: Value) {
        let Some(c) = self.clients.get(&client) else {
            return;
        };
        if message["method"] == "screens.next" {
            match &c.feed {
                #[cfg(windows)]
                Some(Feed::Shows(watch)) => {
                    let number = |key: &str| message["params"][key].as_u64().unwrap_or(0) as u32;
                    watch.shown(number("screen"), number("epoch"));
                }
                Some(Feed::Brings { shown, .. }) => drop(shown.send(message["params"].clone())),
                None => {}
            }
            return;
        }
        let out = c.out.clone();
        let feed = if message["method"] != "screens.watch" {
            Err("Unknown method".to_string())
        } else if c.remote {
            self.may_see_screens(client)
        } else {
            self.may_bring_screens(client, &message["params"])
        };
        match feed {
            // The answer goes first, the pictures follow it.
            Ok((name, start)) => {
                self.answer(client, message, Ok(json!({ "name": name })));
                let feed = start(self, out);
                if let Some(c) = self.clients.get_mut(&client) {
                    c.feed = Some(feed);
                }
            }
            Err(e) => self.answer(client, message, Err(e)),
        }
    }

    fn may_see_screens(&self, client: u64) -> Result<(String, Start), String> {
        if !self.clients.get(&client).is_some_and(|c| c.greeted) {
            return Err(super::group::NOT_MEMBER.into());
        }
        if !self.is_computer(client) {
            return Err(super::providers::UNKNOWN_THERE.into());
        }
        #[cfg(windows)]
        return Ok((
            self.computer_name(),
            Box::new(|_, out| Feed::Shows(crate::screens::Watch::start(out))),
        ));
        #[cfg(not(windows))]
        Err("Only a Windows computer shows its screens so far".into())
    }

    fn may_bring_screens(
        &mut self,
        client: u64,
        params: &Value,
    ) -> Result<(String, Start), String> {
        if !self.decides(client) {
            return Err("Only the user opens this, in shellrunner's window.".into());
        }
        let group = &self.devices.group;
        let member = params["peer"]
            .as_str()
            .filter(|id| *id != group.me)
            .and_then(|id| group.member(id))
            .filter(|m| m.computer() && !m.address.is_empty())
            .ok_or("There is no such computer in the group")?;
        let login = crate::peers::Login {
            me: group.me.clone(),
            secret: group.secret.clone(),
            to: member.id.clone(),
        };
        let address = member.address.clone();
        let name = self.member_name(&login.to);
        let start: Start = Box::new(move |core, out| {
            let (shown, asked) = unbounded_channel();
            let link = crate::peers::watch(address, login, asked, move |frame: Frame| {
                let _ = out.send(frame);
            });
            Feed::Brings {
                shown,
                link: core.runtime.spawn(link),
            }
        });
        Ok((name, start))
    }
}

type Start = Box<dyn FnOnce(&Core, UnboundedSender<Frame>) -> Feed>;
