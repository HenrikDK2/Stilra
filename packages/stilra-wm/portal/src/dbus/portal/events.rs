//! Portal reactions to wm requests and to finished picker and stream work.
use super::Portal;
use crate::permissions::grants::Persist;
use crate::permissions::revoke::{self, Revoked};
use crate::screencast::GrantNotice;
use crate::session::environment;
use crate::session::scope;
use wm_portal_core::bus::Awaiting;
use wm_portal_core::compositor::wm::WmEvent;

use std::io;
use stilra_dbus::{Kind, Message};

impl Portal {
    pub(super) fn method_reply(&mut self, reply: &Message) -> io::Result<()> {
        let awaiting = {
            let systemd = self.frontend.systemd_owner();
            let permissions = self.frontend.permissions_owner();
            self.bus.take_from_owner(reply, |awaiting| match awaiting {
                Awaiting::Environment(_) | Awaiting::Scope { .. } => systemd,
                Awaiting::Revoke(_) => permissions,
                Awaiting::ShortcutOwner(_) | Awaiting::Nothing => Some("org.freedesktop.DBus"),
            })
        };
        match awaiting {
            Some(Awaiting::Environment(step)) => environment::reply(&mut self.bus, step, reply),
            Some(Awaiting::Revoke(step)) => revoke::reply(&mut self.bus, step, reply),
            Some(Awaiting::ShortcutOwner(ticket)) => self
                .with_shortcuts(|shortcuts, env| shortcuts.owner_credentials(ticket, reply, env)),
            Some(Awaiting::Scope { unit }) => {
                if reply.kind == Kind::Error {
                    stilra_log::debug!(
                        "app",
                        "wm-portal: scope {unit} failed: {:?}",
                        reply.error_name
                    );
                }

                Ok(())
            }
            Some(Awaiting::Nothing) | None => Ok(()),
        }
    }

    /// Handles wm's private connection. Returns false once wm is gone: the
    /// portal belongs to that wm and exits with it.
    pub(super) fn wm_ready(&mut self) -> io::Result<bool> {
        let Some(wm) = &mut self.wm else {
            return Ok(true);
        };

        let mut events = std::mem::take(&mut self.wm_events);

        if let Err(error) = wm.dispatch(&mut events) {
            stilra_log::info!("app", "wm-portal: compositor connection lost: {error}");
            return Ok(false);
        }

        let handled = self.handle_wm_events(&mut events);

        self.wm_events = events;
        handled?;
        self.picker.dispatch();

        if let Some(wm) = &mut self.wm {
            wm.flush();
        }

        Ok(true)
    }

    /// Handles events wm sent before the loop started (config on bind).
    pub(super) fn wm_queued(&mut self) -> io::Result<()> {
        let Some(wm) = &mut self.wm else {
            return Ok(());
        };

        let mut events = std::mem::take(&mut self.wm_events);

        wm.take_events(&mut events);

        let handled = self.handle_wm_events(&mut events);

        self.wm_events = events;

        handled
    }

    /// Handles and drains `events`; on error the rest are dropped.
    fn handle_wm_events(&mut self, events: &mut Vec<WmEvent>) -> io::Result<()> {
        for event in events.drain(..) {
            match event {
                WmEvent::Scope { pid, desktop_id } => {
                    scope::request(&mut self.bus, pid, &desktop_id)?
                }
                WmEvent::Revoke { id } => self.revoke(&id)?,
                WmEvent::Remember(ask) => self.remember = ask,
                WmEvent::Consent(request) => self.picker.consent(request),
                WmEvent::ConsentCancelled(object) => self.picker.consent_cancelled(&object),
                WmEvent::MaxFps(max_fps) => self.streams.set_max_fps(max_fps),
                WmEvent::ShortcutOwner { session, available } => {
                    self.with_shortcuts(|shortcuts, env| {
                        shortcuts.owner_status(&session, available, env)
                    })?
                }
                WmEvent::ShortcutStatus { session, id, bound } => {
                    self.shortcut_status(&session, &id, bound)?
                }
                WmEvent::ShortcutActivated {
                    session,
                    id,
                    time,
                    pressed,
                } => self.shortcut_activated(&session, &id, time, pressed)?,
                WmEvent::Capture { key, event } if self.screenshots.owns_key(key) => {
                    self.screenshot_capture(key, event)?
                }
                WmEvent::Capture { key, event } => self.streams.capture_event(key, event),
            }
        }

        Ok(())
    }

    /// Sends what the stream producer asked of wm in the last batch.
    pub(super) fn forward_wm_requests(&mut self) {
        let mut requests = std::mem::take(&mut self.wm_requests);

        self.streams.take_wm_requests(&mut requests);

        if let Some(wm) = &mut self.wm
            && !requests.is_empty()
        {
            wm.apply(requests.drain(..));
        }

        requests.clear();
        self.wm_requests = requests;
    }

    /// Revoke or Forget: delete the entry, then its PermissionStore tokens.
    fn revoke(&mut self, id: &str) -> io::Result<()> {
        let grant = self.grants.remove(id);
        let pending = self.screencast.revoke_grant(id);

        for (ticket, _) in &pending {
            self.streams.stop(*ticket);
        }

        if let Some(wm) = &mut self.wm {
            wm.grant_removed(id);
        }

        for (_, call) in pending {
            self.bus.send(crate::screencast::response(
                &call,
                crate::screencast::RESPONSE_CANCELLED,
                vec![],
            ))?;
        }

        if let Some(grant) = grant {
            let revoked = Revoked {
                id: id.into(),
                app_key: grant.app_key,
            };

            revoke::start(&mut self.bus, revoked)?;
        }

        Ok(())
    }

    /// Delivers finished picks and stream starts, then mirrors grant changes.
    pub(super) fn drain_seams(&mut self) -> io::Result<()> {
        let mut outcomes = Vec::new();
        let mut views = Vec::new();

        self.picker.take_views(&mut views);

        if !views.is_empty() {
            self.screenshot_views(views)?;
        }

        self.shortcut_dialogs()?;
        self.access_dialogs()?;
        self.picker.take_outcomes(&mut outcomes);

        for (ticket, outcome) in outcomes {
            if self.screenshots.owns_ticket(ticket) {
                self.screenshot_pick(ticket, outcome)?;
                continue;
            }

            let (mut services, screencast) = self.services();

            screencast.pick_outcome(ticket, outcome, &mut services)?;
        }

        // A pick may start streams that a fake or fast producer finishes at once.
        let mut events = Vec::new();

        self.streams.take_events(&mut events);

        for event in events {
            let (mut services, screencast) = self.services();

            screencast.stream_event(event, &mut services)?;
        }

        let Some(wm) = &mut self.wm else {
            self.notices.clear();
            return Ok(());
        };

        for notice in std::mem::take(&mut self.notices) {
            match notice {
                GrantNotice::Added {
                    id,
                    app_key,
                    label,
                    persist,
                } => wm.grant(&id, &app_key, &label, persist as u32),
                GrantNotice::Removed { id } => wm.grant_removed(&id),
            }
        }

        Ok(())
    }

    /// Sends every live grant once wm can show them (after ready).
    pub(super) fn mirror_all_grants(&mut self) {
        let Some(wm) = &mut self.wm else {
            return;
        };

        for (id, grant) in self.grants.iter() {
            let persist: Persist = grant.persist;

            wm.grant(
                id,
                &grant.app_key,
                &grant.selection.source.label(),
                persist as u32,
            );
        }
    }
}
