//! The udmabuf import of each client buffer, and what bounds them.
mod failed;
#[cfg(test)]
mod tests;

use super::failure::{Failures, wrap_cause};
use super::miss::{Miss, UNWRITTEN_RETRY_NS, next_backoff};
use crate::handlers::Buffer;
use crate::render::gpu::shm_import::ShmImport;
use std::collections::HashMap;
use std::os::fd::AsFd;
use stilra_sys::shm_dmabuf::{self, Budget, CLIENT_PIN_LIMIT, Layout, Limits, TOTAL_PIN_LIMIT};
use stilra_sys::shm_route::{Cause, Step};
use stilra_sys_vulkan::vk::{Canvas, ShmSource};
use wayland_server::Resource;
use wayland_server::backend::{ClientId, ObjectId};
use wayland_server::protocol::wl_buffer::WlBuffer;

/// Images below this copy on the CPU: the copy costs less than holding the buffer.
const MIN_BYTES: u64 = 64 << 10;
/// Caps on what clients pin. An import is a Vulkan buffer and a memory object beside
/// its pages; a client is a connection, so the totals are what bounds the compositor.
const LIMITS: Limits = Limits {
    client_bytes: CLIENT_PIN_LIMIT,
    total_bytes: TOTAL_PIN_LIMIT,
    client_imports: 64,
    total_imports: 512,
    reserved_bytes: 64 << 20,
    reserved_imports: 4,
    rate: 16,
    rate_window_ns: 1_000_000_000,
};

/// How often a buffer that is not imported yet was committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seen {
    /// Once, by the preparation of a commit that has not applied yet.
    Prepared,
    /// Once or more.
    Committed,
}

impl Seen {
    /// The state after one more sighting, and whether that sighting belongs to a
    /// second commit, where the buffer is worth an import. A commit is seen when it
    /// is prepared (`prepare`), when it applies, or both.
    pub(super) fn again(seen: Option<Self>, prepare: bool) -> (Self, bool) {
        match (seen, prepare) {
            (None, true) => (Self::Prepared, false),
            (None | Some(Self::Prepared), false) => (Self::Committed, false),
            (Some(Self::Prepared), true) | (Some(Self::Committed), _) => (Self::Committed, true),
        }
    }
}

/// What is known about one `wl_buffer`.
enum Slot<S> {
    Seen(Seen),
    Imported {
        source: S,
        offset: usize,
        client: ClientId,
        /// Pinned bytes, charged to `client`.
        len: u64,
    },
    /// The kernel or the device refused it, for this reason; it copies on the CPU for good.
    Refused(Cause),
    /// A transient errno stopped its import (`shm-import-retry`): tried again from
    /// `retry_at`, waiting longer after each failure.
    Backoff {
        retry_at: u64,
        backoff: u64,
        cause: Cause,
    },
    /// Some of its pages did not exist yet (the client had not drawn them): it is
    /// tried again from `retry_at`, waiting longer after each refusal.
    Unwritten {
        retry_at: u64,
        backoff: u64,
    },
}

/// `S` is the import a hit returns; tests stand a plain value in for the Vulkan buffer.
pub(super) struct Imports<S = ShmSource> {
    slots: HashMap<ObjectId, Slot<S>>,
    budget: Budget<ClientId>,
    /// Largest dma-buf the udmabuf driver creates.
    limit: u64,
    /// Why the last `expects` or `source` answered no (`shm-route` trace).
    pub(super) miss: Option<Miss>,
    /// The step and errno behind a `Miss::Refused` answer.
    cause: Cause,
    failures: Failures,
}

impl<S> Default for Imports<S> {
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            budget: Budget::new(LIMITS),
            limit: shm_dmabuf::size_limit(),
            miss: None,
            cause: Cause::NONE,
            failures: Failures::default(),
        }
    }
}

impl<S: Clone> Imports<S> {
    /// What a first import of shm buffer `resource` would pin and for whom; None for
    /// buffers never held. No system call.
    fn candidate(resource: &WlBuffer) -> Option<(&Buffer, Layout, ClientId)> {
        let buffer = resource.data::<Buffer>()?;
        let layout = Layout {
            offset: buffer.offset as u64,
            stride: buffer.stride as u64,
            width: u32::try_from(buffer.w).ok()?,
            height: u32::try_from(buffer.h).ok()?,
        };

        if !worth_holding(buffer.ten_bit, layout.width, layout.height) {
            return None;
        }

        Some((buffer, layout, resource.client()?.id()))
    }

    /// Whether the commit of `resource` being prepared is expected to be held, so
    /// that no CPU copy starts for it off the loop. Counts the commit as seen.
    pub(super) fn expects(&mut self, resource: &WlBuffer, now: u64) -> bool {
        let candidate = Self::candidate(resource).map(|(_, layout, client)| (layout, client));
        let answer = self.expect(resource.id(), candidate, now);
        self.miss = answer.err();

        answer.is_ok()
    }

    /// The step and errno of the last `Miss::Refused` answer; none for other answers.
    pub(super) fn cause(&self) -> Cause {
        if self.miss == Some(Miss::Refused) {
            self.cause
        } else {
            Cause::NONE
        }
    }

    fn refused(&mut self, cause: Cause) -> Miss {
        self.cause = cause;

        Miss::Refused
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

impl Imports<ShmSource> {
    /// The import of shm buffer `resource`, whose commit is applying: made on the
    /// buffer's second commit. None when the buffer is refused, seen for the first
    /// time, or its client is at a limit.
    pub(super) fn source(
        &mut self,
        import: &ShmImport,
        canvas: &Canvas,
        resource: &WlBuffer,
        now: u64,
    ) -> Option<(ShmSource, usize)> {
        let answer = self.import(import, canvas, resource, now);
        self.miss = answer.as_ref().err().copied();

        answer.ok()
    }

    fn import(
        &mut self,
        import: &ShmImport,
        canvas: &Canvas,
        resource: &WlBuffer,
        now: u64,
    ) -> Result<(ShmSource, usize), Miss> {
        let ShmImport::Udmabuf(device) = import else {
            return Err(self.refused(Cause::new(Step::CopyRoute, 0)));
        };

        let candidate = Self::candidate(resource);
        let buffer = candidate.as_ref().map(|(buffer, ..)| *buffer);
        let keyed = candidate.map(|(_, layout, client)| (layout, client));

        self.import_with(resource.id(), keyed, now, |layout, limit| {
            let buffer = buffer.ok_or((false, Cause::NONE))?;

            shm_dmabuf::wrap_image(device, buffer.file.as_fd(), layout, limit)
                .map_err(|error| (shm_dmabuf::unwritten(&error), wrap_cause(&error)))
                .and_then(|range| {
                    let source = canvas
                        .import_shm_step(range.dmabuf.as_fd(), range.len)
                        .map_err(|failure| (false, failure.cause))?;

                    Ok((source, range.offset as usize, range.len))
                })
        })
    }
}

impl<S: Clone> Imports<S> {
    /// The import of the buffer `key`: the decisions of [`Self::source`] with the import
    /// itself, `attempt(layout, limit)`, handed in. It fails with whether the pages were
    /// not written yet, and the failing cause.
    pub(super) fn import_with(
        &mut self,
        key: ObjectId,
        candidate: Option<(Layout, ClientId)>,
        now: u64,
        attempt: impl FnOnce(&Layout, u64) -> Result<(S, usize, u64), (bool, Cause)>,
    ) -> Result<(S, usize), Miss> {
        let (seen, backoff) = match self.slots.get(&key) {
            Some(Slot::Imported { source, offset, .. }) => return Ok((source.clone(), *offset)),
            Some(Slot::Refused(cause)) => return Err(self.refused(*cause)),
            Some(Slot::Backoff {
                retry_at, cause, ..
            }) if now < *retry_at => return Err(self.refused(*cause)),
            Some(Slot::Backoff { backoff, .. }) => (Some(Seen::Committed), Some(*backoff)),
            Some(Slot::Unwritten { retry_at, .. }) if now < *retry_at => {
                return Err(Miss::Unwritten);
            }
            Some(Slot::Unwritten { backoff, .. }) => (Some(Seen::Committed), Some(*backoff)),
            Some(Slot::Seen(seen)) => (Some(*seen), None),
            None => (None, None),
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
        let (seen, import) = Seen::again(seen, false);

        if backoff.is_none() {
            self.slots.insert(key.clone(), Slot::Seen(seen));
        }

        if !import {
            return Err(Miss::SeenOnce);
        }

        let Ok((_, len)) = shm_dmabuf::admit(&layout, self.limit) else {
            self.slots.insert(key, Slot::Refused(Cause::NONE));

            return Err(Miss::Layout);
        };

        // Limits can free up later: the buffer stays seen, not refused.
        let crowding = self.budget.crowding(&client, len);

        if !(self.budget.allows(&client, len) || crowding.is_some()) {
            return Err(Miss::Limits);
        }

        if !self.budget.start(&client, now) {
            return Err(Miss::Rate);
        }

        // The totals are spent and this client is owed a share: the heaviest gives
        // up an import, which copies on the CPU until it is imported again. A hold
        // or frame still using that import keeps its pages until it is done.
        if let Some(heaviest) = crowding {
            self.evict(&heaviest);

            if !self.budget.allows(&client, len) {
                return Err(Miss::Limits);
            }
        }

        let imported = attempt(&layout, self.limit);

        let (source, offset, len) = match imported {
            Ok(imported) => imported,
            // The client may still draw the missing pages: try again later.
            Err((true, _)) => {
                let backoff = backoff.map_or(UNWRITTEN_RETRY_NS, next_backoff);
                self.slots.insert(
                    key,
                    Slot::Unwritten {
                        retry_at: now.saturating_add(backoff),
                        backoff,
                    },
                );

                return Err(Miss::Unwritten);
            }
            Err((false, cause)) => {
                let size = (layout.width, layout.height, len);

                return Err(self.import_failed(key, cause, (retry, backoff), size, now));
            }
        };

        self.failures.succeeded(retry);

        if !self.budget.charge(&client, len) {
            return Err(Miss::Limits);
        }

        self.slots.insert(
            key,
            Slot::Imported {
                source: source.clone(),
                offset,
                client,
                len,
            },
        );

        Ok((source, offset))
    }

    /// Drops the largest import of `client` and its pin. A frame still copying from
    /// it keeps the pages until it completes.
    fn evict(&mut self, client: &ClientId) {
        let largest = self
            .slots
            .iter()
            .filter_map(|(key, slot)| match slot {
                Slot::Imported {
                    client: owner, len, ..
                } if owner == client => Some((*len, key)),
                _ => None,
            })
            .max_by_key(|(len, _)| *len)
            .map(|(_, key)| key.clone());

        if let Some(key) = largest
            && let Some(Slot::Imported { len, .. }) = self.slots.remove(&key)
        {
            self.budget.release(client, len);
        }
    }

    /// `buffer` was destroyed: its import and pin go.
    pub(super) fn forget(&mut self, buffer: &ObjectId) {
        if let Some(Slot::Imported { client, len, .. }) = self.slots.remove(buffer) {
            self.budget.release(&client, len);
        }
    }
}

/// Whether an image is held at all: eight-bit, and large enough that the CPU copy
/// costs more than keeping the buffer from its client for a frame.
pub(super) fn worth_holding(ten_bit: bool, width: u32, height: u32) -> bool {
    !ten_bit && (u64::from(width) * u64::from(height)).saturating_mul(4) >= MIN_BYTES
}
