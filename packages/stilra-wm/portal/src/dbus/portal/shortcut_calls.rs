//! Portal glue for [`GlobalShortcuts`]: calls, frontend changes and wm events.
use super::Portal;
use crate::dbus::frontend::ACCESS_DENIED;
use wm_portal_shortcuts::{self as shortcuts, Env, GlobalShortcuts};

use std::io;
use stilra_dbus::Message;

impl Portal {
    /// Runs `step` on the shortcut sessions with the services they need.
    pub(super) fn with_shortcuts<R>(
        &mut self,
        step: impl FnOnce(&mut GlobalShortcuts, &mut Env) -> R,
    ) -> R {
        let mut env = Env {
            bus: &mut self.bus,
            wm: self.wm.as_mut(),
            picker: self.picker.as_mut(),
        };

        step(&mut self.shortcuts, &mut env)
    }

    pub(super) fn shortcuts_call(&mut self, call: &Message) -> io::Result<()> {
        self.with_shortcuts(|shortcuts, env| shortcuts.call(call, env))
    }

    /// Listing and the editor dialog are for any peer of the user's bus; the
    /// methods that persist or drop triggers without a dialog are the frontend's.
    pub(super) fn manage_call(&mut self, call: &Message) -> io::Result<()> {
        if shortcuts::edits_without_dialog(call.member.as_deref())
            && !self.frontend.allows(call.sender.as_deref())
        {
            let denied = call.error(ACCESS_DENIED, "caller is not the portal frontend");

            return self.bus.send(denied);
        }

        self.shortcuts_call(call)
    }

    pub(super) fn shortcuts_close_all(&mut self) -> io::Result<()> {
        self.with_shortcuts(|shortcuts, env| shortcuts.close_all(env))
    }

    pub(super) fn shortcut_status(
        &mut self,
        session: &str,
        id: &str,
        bound: bool,
    ) -> io::Result<()> {
        self.with_shortcuts(|shortcuts, env| shortcuts.status(session, id, bound, env))
    }

    /// Delivers the answers of finished approval dialogs.
    pub(super) fn shortcut_dialogs(&mut self) -> io::Result<()> {
        let mut answers = Vec::new();

        self.picker.take_binds(&mut answers);

        for (ticket, outcome) in answers {
            self.with_shortcuts(|shortcuts, env| shortcuts.bind_answer(ticket, outcome, env))?;
        }

        Ok(())
    }

    pub(super) fn shortcut_activated(
        &mut self,
        session: &str,
        id: &str,
        time: u32,
        pressed: bool,
    ) -> io::Result<()> {
        self.with_shortcuts(|shortcuts, env| shortcuts.activated(session, id, time, pressed, env))
    }
}
