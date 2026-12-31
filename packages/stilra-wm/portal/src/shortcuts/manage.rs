//! Manage entry: edit or revoke a remembered trigger after approval.
//!
//! `org.stilra.PortalShortcuts` on the portal object. List and Manage are open
//! to the user's session bus; Revoke and SetTrigger require the current portal
//! frontend. A settings tool or `busctl` calls:
//! - `List()`: lists live and remembered shortcuts by app.
//! - `Manage(app_id)`: opens that app's shortcut editor.
//! - `Revoke(app_id, shortcut_id)`: forgets the trigger; live shortcuts lose it.
//! - `SetTrigger(app_id, shortcut_id, trigger)`: remembers a new trigger (XDG
//!   spelling) and rebinds live shortcuts when wm accepts it.
//!
//! Each live shortcut that changes sends `ShortcutsChanged` for its session.
use super::{Env, GlobalShortcuts, shortcut_array, trigger::Trigger};

use std::io;
use stilra_dbus::{Message, Value};

mod dialog;

pub(super) use dialog::Management;

pub const MANAGE: &str = "org.stilra.PortalShortcuts";

const INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";

/// Manage methods that change remembered triggers with no approval dialog.
pub fn edits_without_dialog(member: Option<&str>) -> bool {
    matches!(member, Some("SetTrigger" | "Revoke"))
}

/// A new trigger wm has not judged yet.
pub(super) struct Edit {
    pub(super) session: String,
    id: String,
    trigger: String,
    trigger_description: String,
    /// What wm held before; bound again when wm refuses the new one.
    previous: String,
    cancelled: bool,
}

impl GlobalShortcuts {
    pub fn manage(&mut self, call: &Message, env: &mut Env) -> io::Result<()> {
        let member = call.member.as_deref().unwrap_or("");

        match (member, call.body.as_slice()) {
            ("List", []) => env.bus.send(call.reply(vec![self.list_managed()])),
            ("Manage", [Value::String(app_id)]) if !app_id.is_empty() => {
                match self.manage_dialog(app_id, env) {
                    Ok(()) => env.bus.send(call.reply(vec![])),
                    Err((name, message)) => env.bus.send(call.error(name, message)),
                }
            }
            ("Revoke", [Value::String(app_id), Value::String(id)]) => {
                self.revoke(app_id, id, env)?;
                env.bus.send(call.reply(vec![]))
            }
            (
                "SetTrigger",
                [
                    Value::String(app_id),
                    Value::String(id),
                    Value::String(trigger),
                ],
            ) => {
                let Some(parsed) = Trigger::parse(trigger) else {
                    return env
                        .bus
                        .send(call.error(INVALID_ARGS, "trigger does not parse"));
                };

                self.set_trigger(app_id, id, trigger, &parsed, env);
                env.bus.send(call.reply(vec![]))
            }
            _ => env
                .bus
                .send(call.error(INVALID_ARGS, "unknown method or arguments")),
        }
    }

    fn revoke(&mut self, app_id: &str, id: &str, env: &mut Env) -> io::Result<()> {
        self.store.forget(app_id, id);
        let ready = self.retire_pending(app_id, id, env.wm.as_deref_mut(), env.picker);

        for edit in &mut self.edits {
            if edit.id == id
                && self
                    .sessions
                    .get(&edit.session)
                    .is_some_and(|session| session.app_id == app_id)
            {
                edit.cancelled = true;
            }
        }

        let paths: Vec<String> = self.live_sessions(app_id, id);

        for path in paths {
            let Some(session) = self.sessions.get_mut(&path) else {
                continue;
            };

            // perf-ok: security-sensitive path
            let Some(index) = session.bound.iter().position(|bound| bound.id == id) else {
                continue;
            };

            // The shortcut stays listed, without a trigger.
            let bound = &mut session.bound[index];

            bound.trigger.clear();
            bound.trigger_description.clear();

            let bound = bound.clone();

            if let Some(wm) = env.wm.as_deref_mut() {
                wm.bind_shortcut(&path, id, "");
            }

            self.changed(&path, &[&bound], env)?;
        }

        // Completing a disabled entry earlier would include it in the loop above.
        for pending in ready {
            self.advance(pending, env)?;
        }

        Ok(())
    }

    fn set_trigger(
        &mut self,
        app_id: &str,
        id: &str,
        trigger: &str,
        parsed: &Trigger,
        env: &mut Env,
    ) {
        let live = self.live_sessions(app_id, id);

        if live.is_empty() {
            self.store.remember(app_id, id, trigger);
            return;
        }

        for path in live {
            if self
                .edits
                .iter()
                .any(|edit| edit.session == path && edit.id == id)
            {
                continue;
            }

            let previous = self.sessions[&path]
                .bound
                .iter()
                .find(|bound| bound.id == id)
                .map(|bound| bound.trigger.clone())
                .unwrap_or_default();

            let Some(wm) = env.wm.as_deref_mut() else {
                continue;
            };

            wm.bind_shortcut(&path, id, &parsed.combo);

            self.edits.push(Edit {
                session: path,
                id: id.into(),
                trigger: trigger.into(),
                trigger_description: parsed.description.clone(),
                previous,
                cancelled: false,
            });
        }
    }

    /// Paths of the sessions of `app_id` holding shortcut `id`.
    fn live_sessions(&self, app_id: &str, id: &str) -> Vec<String> {
        self.sessions
            .iter()
            .filter(|(_, session)| {
                session.app_id == app_id
                    && session
                        .bound
                        .iter()
                        .any(|bound| bound.id == id && !bound.focused)
            })
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// wm judged a manage edit: true when `session` and `id` were one.
    pub(super) fn edit_status(
        &mut self,
        session_handle: &str,
        id: &str,
        accepted: bool,
        env: &mut Env,
    ) -> io::Result<bool> {
        let Some(index) = self
            .edits
            .iter()
            .position(|edit| edit.session == session_handle && edit.id == id)
        else {
            return Ok(false);
        };

        let edit = self.edits.remove(index);

        if edit.cancelled {
            return Ok(true);
        }

        let Some(session) = self.sessions.get_mut(session_handle) else {
            return Ok(true);
        };

        if !accepted {
            // A revoke that came meanwhile stays revoked.
            if session
                .bound
                .iter()
                .any(|bound| bound.id == id && bound.trigger == edit.previous)
            {
                self.restore(&edit, env);
            }

            return Ok(true);
        }

        let Some(bound) = session.bound.iter_mut().find(|bound| bound.id == id) else {
            return Ok(true);
        };

        bound.trigger = edit.trigger.clone();
        bound.trigger_description = edit.trigger_description;

        let bound = bound.clone();
        let app_id = session.app_id.clone();

        self.store.remember(&app_id, id, &edit.trigger);
        self.changed(session_handle, &[&bound], env)?;

        Ok(true)
    }

    /// wm refused the edit: it holds the old trigger again.
    fn restore(&self, edit: &Edit, env: &mut Env) {
        let Some(parsed) = Trigger::parse(&edit.previous) else {
            return;
        };

        if let Some(wm) = env.wm.as_deref_mut() {
            wm.bind_shortcut(&edit.session, &edit.id, &parsed.combo);
        }
    }

    /// `ShortcutsChanged(session, shortcuts)`.
    fn changed(&self, session: &str, shortcuts: &[&super::Bound], env: &mut Env) -> io::Result<()> {
        let Some(owner) = self.sessions.get(session) else {
            return Ok(());
        };
        let body = vec![
            Value::Path(session.into()),
            shortcut_array(shortcuts.iter().copied()),
        ];
        let mut signal = Message::signal(
            crate::dbus::portal::OBJECT_PATH,
            super::INTERFACE,
            "ShortcutsChanged",
            body,
        );
        signal.destination = Some(owner.frontend.clone());
        env.bus.send(signal)
    }
}
