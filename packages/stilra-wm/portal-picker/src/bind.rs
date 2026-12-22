//! The GlobalShortcuts approval seam: what the dialog shows, what the user
//! answers, and the scripted answer the headless pick flows use.

pub(crate) mod keys;
pub(crate) mod ui;

/// One shortcut the dialog lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindItem {
    pub id: String,
    pub description: String,
    /// Trigger in the XDG spelling (`CTRL+ALT+a`); empty for none.
    pub trigger: String,
    /// wm refused the trigger: it parses badly, a wm bind owns it or another
    /// shortcut holds it.
    pub conflict: bool,
}

/// A BindShortcuts call waiting for the user.
#[derive(Clone, Debug)]
pub struct BindRequest {
    /// Own ticket space: one open dialog per call.
    pub ticket: u64,
    pub app_id: String,
    /// wm verified the session's Wayland client for a focus-only binding.
    pub focus_available: bool,
    pub manage: bool,
    pub items: Vec<BindItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindOutcome {
    Allow {
        /// Shortcut id and its final trigger, for every listed shortcut.
        triggers: Vec<(String, String)>,
        remember: bool,
    },
    Deny,
}

/// Test hook answering every dialog at once: allow and remember, except a
/// dialog the portal reopens for the same call, which is denied.
#[derive(Default)]
pub struct BindScript {
    answers: Vec<(u64, BindOutcome)>,
    /// Tickets answered once already.
    seen: Vec<u64>,
}

impl BindScript {
    pub fn open(&mut self, request: &BindRequest) {
        let again = self.seen.contains(&request.ticket);

        self.seen.push(request.ticket);

        let outcome = if again {
            BindOutcome::Deny
        } else {
            allow(request)
        };

        self.answers.push((request.ticket, outcome));
    }

    pub fn close(&mut self, ticket: u64) {
        self.answers.retain(|(open, _)| *open != ticket);
    }

    pub fn take(&mut self, answers: &mut Vec<(u64, BindOutcome)>) {
        answers.append(&mut self.answers);
    }
}

fn allow(request: &BindRequest) -> BindOutcome {
    let triggers = request
        .items
        .iter()
        .map(|item| (item.id.clone(), item.trigger.clone()))
        .collect();

    BindOutcome::Allow {
        triggers,
        remember: true,
    }
}
