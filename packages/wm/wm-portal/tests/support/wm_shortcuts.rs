//! GlobalShortcuts on the fake wm: records `bind_shortcut`, answers with
//! `shortcut_status` and sends presses and releases.
use super::wm::{FakeWm, WmState, protocol::wm_share_v1};

/// One `bind_shortcut` request from the portal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindRecord {
    pub session: String,
    pub id: String,
    pub trigger: String,
}

/// What the portal asked of wm for shortcuts, and how wm answers.
#[derive(Default)]
pub struct ShortcutState {
    pub binds: Vec<BindRecord>,
    /// Sessions of `unbind_shortcuts`.
    pub unbinds: Vec<String>,
    /// Triggers wm rejects, as a wm key bind owning them would.
    pub rejected: Vec<String>,
}

/// Records a shortcut request and answers `bind_shortcut`.
pub(super) fn shortcut_request(state: &mut WmState, request: wm_share_v1::Request) {
    match request {
        wm_share_v1::Request::BindShortcut {
            session,
            id,
            trigger,
        } => {
            let bound = !state.shortcuts.rejected.contains(&trigger);

            state
                .share()
                .shortcut_status(session.clone(), id.clone(), bound.into());
            state.shortcuts.binds.push(BindRecord {
                session,
                id,
                trigger,
            });
        }
        wm_share_v1::Request::UnbindShortcuts { session } => state.shortcuts.unbinds.push(session),
        _ => {}
    }
}

impl FakeWm {
    /// A bound key went down (`pressed`) or up.
    pub fn shortcut_activated(&mut self, session: &str, id: &str, pressed: bool) {
        self.state
            .share()
            .shortcut_activated(session.into(), id.into(), 1000, pressed.into());
        self.flush();
    }
}
