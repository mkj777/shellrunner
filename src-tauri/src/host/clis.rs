//! Keeps the list of installed agent CLIs fresh while a window is open.

use super::{Core, Msg};
use crate::clis::{installed, Asked, Installed};

/// Seconds between two looks at what is installed.
const EVERY: f64 = 30.0;

pub(super) struct Clis {
    pub found: Vec<Installed>,
    /// None while a look is under way.
    asked: Option<Asked>,
    looked: f64,
}

impl Default for Clis {
    fn default() -> Clis {
        Clis {
            found: Vec::new(),
            asked: Some(Asked::default()),
            looked: 0.0,
        }
    }
}

impl Core {
    /// Looks on a thread of its own, as folders on the PATH can be slow and programs are asked
    /// for their version.
    pub(super) fn look_for_clis(&mut self, now: f64) {
        let window = self.clients.values().any(|c| c.greeted && !c.remote);
        if !window || (now - self.clis.looked).abs() < EVERY {
            return;
        }
        let Some(mut asked) = self.clis.asked.take() else {
            return;
        };
        self.clis.looked = now;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let found = installed(&mut asked);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.state_dirty |= core.clis.found != found;
                core.clis.found = found;
                core.clis.asked = Some(asked);
            })));
        });
    }
}
