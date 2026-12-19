//! Fast slot lookups and pre-apply `expects` checks for `Imports`.
use super::{Imports, Seen, Slot};
use crate::render::gpu::shm_holds::miss::Miss;
use stilra_sys_dmabuf::shm_dmabuf::{self, Layout};
use wayland_server::Resource;
use wayland_server::backend::{ClientId, ObjectId};
use wayland_server::protocol::wl_buffer::WlBuffer;

impl<S: Clone> Imports<S> {
    /// Returns a cached terminal answer from `self.slots` without touching `WlBuffer`
    /// data or pool syscalls. `None` means the buffer still needs evaluation.
    pub(super) fn cached_slot(
        &mut self,
        key: &ObjectId,
        now: u64,
    ) -> Option<Result<(S, usize), Miss>> {
        match self.slots.get(key) {
            Some(Slot::Imported { source, offset, .. }) => Some(Ok((source.clone(), *offset))),
            Some(Slot::Refused(cause)) => {
                let cause = *cause;
                Some(Err(self.refused(cause)))
            }
            Some(Slot::Backoff {
                retry_at, cause, ..
            }) if now < *retry_at => {
                let cause = *cause;
                Some(Err(self.refused(cause)))
            }
            Some(Slot::Unwritten { retry_at, .. }) if now < *retry_at => Some(Err(Miss::Unwritten)),
            _ => None,
        }
    }

    /// Whether the commit of `resource` being prepared is expected to be held, so
    /// that no CPU copy starts for it off the loop. Checks `self.slots` and cached
    /// pool refusals before evaluating layout or counting commits.
    pub(in crate::render::gpu::shm_holds) fn expects(
        &mut self,
        resource: &WlBuffer,
        now: u64,
    ) -> bool {
        let key = resource.id();
        if let Some(cached) = self.cached_slot(&key, now) {
            let is_ok = cached.is_ok();
            self.miss = cached.err();
            return is_ok;
        }

        let candidate = Self::candidate(resource);
        if let Some((buffer, ..)) = candidate
            && let Some(cause) = self.pools.get(&buffer.file)
        {
            self.slots.insert(key, Slot::Refused(cause));
            let miss = self.refused(cause);
            self.miss = Some(miss);
            return false;
        }

        let keyed = candidate.map(|(_, layout, client)| (layout, client));
        let answer = self.expect(key, keyed, now);
        self.miss = answer.err();

        answer.is_ok()
    }

    pub(super) fn expect(
        &mut self,
        key: ObjectId,
        candidate: Option<(Layout, ClientId)>,
        now: u64,
    ) -> Result<(), Miss> {
        let (seen, retrying) = match self.slots.get(&key) {
            Some(Slot::Imported { .. }) => return Ok(()),
            Some(Slot::Refused(cause)) => return Err(self.refused(*cause)),
            Some(Slot::Backoff {
                retry_at, cause, ..
            }) if now < *retry_at => return Err(self.refused(*cause)),
            Some(Slot::Backoff { .. }) => (Some(Seen::Committed), true),
            Some(Slot::Unwritten { retry_at, .. }) if now < *retry_at => {
                return Err(Miss::Unwritten);
            }
            Some(Slot::Unwritten { .. }) => (Some(Seen::Committed), true),
            Some(Slot::Seen(seen)) => (Some(*seen), false),
            None => (None, false),
        };

        // opt-switch: owner=lead since=2026-12-16
        let retry = stilra_sys::opt!("shm-import-retry");
        if retry {
            stilra_sys::opt_active!("shm-import-retry");
        }

        if let Some(cause) = self.failures.blocked(retry, now) {
            return Err(self.refused(cause));
        }

        let (layout, client) = candidate.ok_or(Miss::Small)?;
        let (seen, import) = Seen::again(seen, true);

        // A retry keeps its backoff until it succeeds.
        if !retrying {
            self.slots.insert(key, Slot::Seen(seen));
        }

        if !import {
            return Err(Miss::SeenOnce);
        }

        let (_, len) = shm_dmabuf::admit(&layout, self.limit).map_err(|_| Miss::Layout)?;

        // A client at its limits keeps its copies off the loop.
        if self.budget.allows(&client, len) || self.budget.crowding(&client, len).is_some() {
            Ok(())
        } else {
            Err(Miss::Limits)
        }
    }
}
