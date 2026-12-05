//! The GlobalShortcuts approval seam: what the dialog shows, what the user
//! answers, and the scripted answer flows use (`WM_TEST_PORTAL_BIND`).
//!
//! Script words: `allow` (remember), `forget` (allow, do not remember),
//! `deny`, `hold` (never answers), `edit <id>=<trigger>...` (allow with
//! those triggers; a dialog the portal reopens for the same call is denied).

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

/// Test hook answering every dialog at once.
pub struct BindScript {
    script: String,
    answers: Vec<(u64, BindOutcome)>,
    /// Tickets answered once already.
    seen: Vec<u64>,
}

impl BindScript {
    pub fn new(script: Option<String>) -> Self {
        Self {
            script: script.unwrap_or_else(|| "allow".into()),
            answers: Vec::new(),
            seen: Vec::new(),
        }
    }

    pub fn open(&mut self, request: &BindRequest) {
        let again = self.seen.contains(&request.ticket);

        self.seen.push(request.ticket);

        let mut words = self.script.split(' ');
        let verb = words.next().unwrap_or("");

        let outcome = match verb {
            "hold" => return,
            "deny" => BindOutcome::Deny,
            _ if again => BindOutcome::Deny,
            "forget" => allow(request, &[], false),
            "edit" => {
                let edits: Vec<(&str, &str)> = words.filter_map(|w| w.split_once('=')).collect();

                allow(request, &edits, true)
            }
            _ => allow(request, &[], true),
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

fn allow(request: &BindRequest, edits: &[(&str, &str)], remember: bool) -> BindOutcome {
    let triggers = request
        .items
        .iter()
        .map(|item| {
            let edited = edits.iter().find(|(id, _)| *id == item.id);
            let trigger = edited.map_or(item.trigger.as_str(), |(_, trigger)| trigger);

            (item.id.clone(), trigger.to_owned())
        })
        .collect();

    BindOutcome::Allow { triggers, remember }
}
