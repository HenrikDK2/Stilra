//! Pending bind state: per-shortcut item, verdict, and approval tracking.
use super::{Approval, GlobalShortcuts, Request, Trigger, WmLink};
use stilra_dbus::Message;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// wm has not answered yet.
    Waiting,
    /// Bound, or no trigger to bind.
    Bound,
    Rejected,
    /// Old bind and clearing-bind verdicts still owned by this request.
    Retiring(u8),
    /// Revoked; completion must not change a newer stored approval.
    Retired,
}

/// A shortcut of a call being judged and approved.
pub(super) struct Item {
    pub(super) id: String,
    pub(super) description: String,
    /// App preference, independent of stored global settings or dialog edits.
    pub(super) preferred: String,
    /// The trigger in the spec's spelling; what the store remembers.
    pub(super) trigger: String,
    pub(super) trigger_description: String,
    pub(super) verdict: Verdict,
    /// The user changed the trigger: a refusal reopens the dialog.
    pub(super) edited: bool,
    /// Already authorized before this BindShortcuts call (remembered or declared).
    pub(super) previously_approved: bool,
}

/// A BindShortcuts call waiting for wm's verdicts or for the user.
pub struct Pending {
    pub call: Message,
    pub(super) session: String,
    pub(in crate::shortcuts) ticket: u64,
    /// The dialog is up.
    pub(in crate::shortcuts) asking: bool,
    pub(super) approval: Approval,
    /// None while resolving the caller via D-Bus and wm.
    pub(super) focus_available: Option<bool>,
    pub(super) remember: bool,
    pub(super) items: Vec<Item>,
}

impl Item {
    pub(super) fn new(request: Request, trigger: String, previously_approved: bool) -> Self {
        Self {
            id: request.id,
            description: request.description,
            preferred: request.preferred_trigger,
            trigger,
            trigger_description: String::new(),
            verdict: Verdict::Waiting,
            edited: false,
            previously_approved,
        }
    }

    /// Sends the trigger to wm; the verdict follows as `shortcut_status`.
    pub(super) fn bind(&mut self, session: &str, wm: Option<&mut WmLink>, approval: Approval) {
        self.verdict = Verdict::Rejected;
        self.trigger_description.clear();

        let Some(trigger) = Trigger::parse(&self.trigger) else {
            // A blank or invalid replacement must also release any older wm grab.
            if let Some(wm) = wm {
                wm.bind_shortcut(session, &self.id, "");
            }
            if self.trigger.is_empty() {
                self.verdict = Verdict::Bound;
            } else {
                stilra_log::info!(
                    "action",
                    trigger = self.trigger.as_str(),
                    "global shortcut trigger does not parse"
                );
            }
            return;
        };

        let Some(wm) = wm.filter(|wm| wm.shortcuts_supported()) else {
            return;
        };

        match approval {
            Approval::Needed | Approval::Reopened if wm.focused_shortcuts_supported() => {
                wm.check_shortcut(session, &self.id, &trigger.combo)
            }
            Approval::Focused => wm.bind_focused_shortcut(session, &self.id, &trigger.combo),
            _ => wm.bind_shortcut(session, &self.id, &trigger.combo),
        }

        self.trigger_description = trigger.description;
        self.verdict = Verdict::Waiting;
    }
}

impl GlobalShortcuts {
    pub(super) fn session_app(&self, session: &str) -> String {
        self.sessions
            .get(session)
            .map(|session| session.app_id.clone())
            .unwrap_or_default()
    }

    /// Removes and returns the waiting binds of a session.
    pub(in crate::shortcuts) fn take_pending(&mut self, session_handle: &str) -> Vec<Pending> {
        let (closed, kept) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|pending| pending.session == session_handle);

        self.pending = kept;

        closed
    }
}
