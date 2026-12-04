//! Portal reactions to wm requests and to finished picker and stream work.
use super::Portal;
use crate::{
    capture::{CaptureEvent, Key},
    grants::Persist,
    revoke::{self, Revoked},
    scope,
    screencast::GrantNotice,
    wm::WmEvent,
};

use std::io;

impl Portal {
    /// Handles wm's private connection. Returns false once wm is gone: the
    /// portal belongs to that wm and exits with it.
    pub(super) fn wm_ready(&mut self) -> io::Result<bool> {
        let Some(wm) = &mut self.wm else {
            return Ok(true);
        };

        let mut events = Vec::new();

        if wm.dispatch(&mut events).is_err() {
            return Ok(false);
        }

        self.handle_wm_events(events)?;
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

        let mut events = Vec::new();

        wm.take_events(&mut events);

        self.handle_wm_events(events)
    }

    fn handle_wm_events(&mut self, events: Vec<WmEvent>) -> io::Result<()> {
        for event in events {
            match event {
                WmEvent::Scope { pid, desktop_id } => {
                    scope::request(&mut self.bus, pid, &desktop_id)?
                }
                WmEvent::Revoke { id } => self.revoke(&id)?,
                WmEvent::Remember(ask) => self.remember = ask,
                WmEvent::Consent(request) => self.picker.consent(request),
                WmEvent::ConsentCancelled(object) => self.picker.consent_cancelled(&object),
                WmEvent::Picker(kind) => self.picker.direct(kind),
                WmEvent::Capture { key, event } => self.capture_event(key, event),
            }
        }

        Ok(())
    }

    /// Capture events for the stream producer; routed by the integration
    /// step of slice S10. Dropping them closes their fds.
    fn capture_event(&mut self, _key: Key, _event: CaptureEvent) {}

    /// Revoke or Forget: delete the entry, then its PermissionStore tokens.
    fn revoke(&mut self, id: &str) -> io::Result<()> {
        if let Some(grant) = self.grants.remove(id) {
            let revoked = Revoked {
                id: id.into(),
                app_key: grant.app_key,
            };

            revoke::start(&mut self.bus, revoked)?;
        }

        if let Some(wm) = &mut self.wm {
            wm.grant_removed(id);
        }

        Ok(())
    }

    /// Delivers finished picks and stream starts, then mirrors grant changes.
    pub(super) fn drain_seams(&mut self) -> io::Result<()> {
        let mut outcomes = Vec::new();

        self.picker.take_outcomes(&mut outcomes);

        for (ticket, outcome) in outcomes {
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
