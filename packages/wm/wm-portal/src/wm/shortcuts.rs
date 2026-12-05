//! GlobalShortcuts requests of the private connection (`wm_share_v1` v2).
//! An older wm lacks them: [`WmLink::shortcuts_supported`] is false and the
//! portal binds nothing.
use super::WmLink;

/// First `wm_share_v1` version with `bind_shortcut`.
pub(super) const SHORTCUTS_VERSION: u32 = 2;

impl WmLink {
    /// wm understands `bind_shortcut`.
    pub fn shortcuts_supported(&self) -> bool {
        self.state.share_version >= SHORTCUTS_VERSION
    }

    /// Asks wm to deliver `trigger` (combo text) for a shortcut; wm answers
    /// with [`WmEvent::ShortcutStatus`](super::WmEvent::ShortcutStatus).
    pub fn bind_shortcut(&mut self, session: &str, id: &str, trigger: &str) {
        if let Some(share) = self
            .state
            .share
            .as_ref()
            .filter(|_| self.shortcuts_supported())
        {
            share.bind_shortcut(session.into(), id.into(), trigger.into());
        }

        self.flush();
    }

    /// Drops every shortcut wm holds for a session.
    pub fn unbind_shortcuts(&mut self, session: &str) {
        if let Some(share) = self
            .state
            .share
            .as_ref()
            .filter(|_| self.shortcuts_supported())
        {
            share.unbind_shortcuts(session.into());
        }

        self.flush();
    }
}
