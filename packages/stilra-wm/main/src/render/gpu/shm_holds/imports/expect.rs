//! Fast slot lookups and pre-apply `expects` checks for `Imports`.
use super::{Imports, Seen, Slot};
use crate::render::gpu::shm_holds::miss::Miss;
use stilra_sys_dmabuf::shm_dmabuf::{self, Layout};
use wayland_server::Resource;
use wayland_server::backend::{ClientId, ObjectId};
use wayland_server::protocol::wl_buffer::WlBuffer;

pub(super) enum Admission<S> {
    Imported((S, usize)),
    Offer(Offer),
}

pub(super) struct Offer {
    pub(super) layout: Layout,
    pub(super) client: ClientId,
    pub(super) len: u64,
    pub(super) crowding: Option<ClientId>,
    pub(super) retry: bool,
    pub(super) backoff: Option<u64>,
}

impl<S: Clone> Imports<S> {
    /// Returns a cached terminal answer from `self.slots` without touching `WlBuffer`
    /// data or pool syscalls. `None` means the buffer still needs evaluation.
    pub(super) fn cached_slot(
        &mut self,
        key: &ObjectId,
        now: u64,
    ) -> Option<Result<(S, usize), Miss>> {
        match self.slots.get_mut(key) {
            Some(Slot::Imported {
                source,
                offset,
                last_used_ns,
                ..
            }) => {
                *last_used_ns = now;
                Some(Ok((source.clone(), *offset)))
            }
            Some(Slot::InvalidLayout) => Some(Err(Miss::Layout)),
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
        self.admit(&key, candidate, now, true).map(drop)
    }

    pub(super) fn admit(
        &mut self,
        key: &ObjectId,
        candidate: Option<(Layout, ClientId)>,
        now: u64,
        prepare: bool,
    ) -> Result<Admission<S>, Miss> {
        if let Some(cached) = self.cached_slot(key, now) {
            return cached.map(Admission::Imported);
        }

        let (seen, backoff) = match self.slots.get(key) {
            Some(Slot::Backoff { backoff, .. } | Slot::Unwritten { backoff, .. }) => {
                (Some(Seen::Committed), Some(*backoff))
            }
            Some(Slot::Seen(seen)) => (Some(*seen), None),
            _ => (None, None),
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
        let (seen, import) = Seen::again(seen, prepare);

        // A retry keeps its backoff until it succeeds.
        if backoff.is_none() {
            self.slots.insert(key.clone(), Slot::Seen(seen));
        }

        if !import {
            return Err(Miss::SeenOnce);
        }

        let Ok((_, len)) = shm_dmabuf::admit(&layout, self.limit) else {
            self.slots.insert(key.clone(), Slot::InvalidLayout);
            return Err(Miss::Layout);
        };

        // Limits can free up later: the buffer stays seen, rather than refused.
        let crowding = self.budget.crowding(&client, len);
        if !self.budget.allows(&client, len) && crowding.is_none() {
            return Err(Miss::Limits);
        }

        Ok(Admission::Offer(Offer {
            layout,
            client,
            len,
            crowding,
            retry,
            backoff,
        }))
    }
}
