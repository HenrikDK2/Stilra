//! The udmabuf import of each client buffer, and what bounds them.
mod candidate;
mod expect;
mod failed;
mod pool_cache;
mod seen;
mod source;
pub(super) use seen::Seen;
#[cfg(feature = "unit-tests")]
mod tests;

use super::failure::Failures;
use super::miss::{Miss, UNWRITTEN_RETRY_NS, next_backoff};
use pool_cache::PoolCache;
use std::collections::HashMap;
use stilra_sys_dmabuf::shm_dmabuf::{
    self, Budget, CLIENT_PIN_LIMIT, Layout, Limits, TOTAL_PIN_LIMIT,
};
use stilra_sys_dmabuf::shm_route::Cause;
#[cfg(feature = "unit-tests")]
use stilra_sys_dmabuf::shm_route::Step;
use stilra_sys_vulkan::vk::ShmSource;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
use wayland_server::backend::{ClientId, ObjectId};

/// Images below this copy on the CPU: the copy costs less than holding the buffer.
const MIN_BYTES: u64 = 64 << 10;
/// Idle time (1 s) before an off-workspace surface's pinned SHM udmabuf import evicts.
const OFF_WORKSPACE_IDLE_NS: u64 = 1_000_000_000;
/// Idle time (3 s) before a visible quiet surface's pinned SHM udmabuf import evicts.
const VISIBLE_IDLE_NS: u64 = 3_000_000_000;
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

/// What is known about one `wl_buffer`.
enum Slot<S> {
    Seen(Seen),
    Imported {
        source: S,
        offset: usize,
        client: ClientId,
        /// Pinned bytes, charged to `client`.
        len: u64,
        /// Surface id that last held this buffer, if known.
        surface: Option<u32>,
        /// Monotonic timestamp (ns) when this import was created or last used.
        last_used_ns: u64,
    },
    /// The kernel or the device refused it, for this reason; it copies on the CPU for good.
    Refused(Cause),
    InvalidLayout,
    /// A transient errno stopped its import: tried again from `retry_at`,
    /// waiting longer after each failure.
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
    pools: PoolCache,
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
            pools: PoolCache::default(),
            budget: Budget::new(LIMITS),
            limit: shm_dmabuf::size_limit(),
            miss: None,
            cause: Cause::NONE,
            failures: Failures::default(),
        }
    }
}

impl<S: Clone> Imports<S> {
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
        use expect::{Admission, Offer};
        let Offer {
            layout,
            client,
            len,
            crowding,
            backoff,
        } = match self.admit(&key, candidate, now, false)? {
            Admission::Imported(imported) => return Ok(imported),
            Admission::Offer(offer) => offer,
        };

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

        let imported = match attempt(&layout, self.limit) {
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

                return Err(self.import_failed(key, cause, backoff, size, now));
            }
        };

        let source = imported.0;
        let offset = imported.1;
        let len = imported.2;

        self.failures.succeeded();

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
                surface: None,
                last_used_ns: now,
            },
        );

        Ok((source, offset))
    }

    /// Associates an active import with `surface_id` and refreshes its idle timestamp.
    pub(super) fn touch_surface(&mut self, key: &ObjectId, surface_id: u32, now: u64) {
        if let Some(Slot::Imported {
            surface,
            last_used_ns,
            ..
        }) = self.slots.get_mut(key)
        {
            *surface = Some(surface_id);
            *last_used_ns = now;
        }
    }

    /// Whether any `wl_buffer` currently holds a pinned udmabuf import.
    pub(super) fn has_imported(&self) -> bool {
        self.slots
            .values()
            .any(|slot| matches!(slot, Slot::Imported { .. }))
    }

    /// Evicts idle and off-workspace `Slot::Imported` udmabuf pins, releasing their
    /// pin budget while leaving `wl_buffer` eligible for re-import on future commits.
    /// Returns the remaining wait until the next non-pending import expires, if any.
    pub(super) fn purge_idle(
        &mut self,
        now: u64,
        is_shown: impl Fn(u32) -> bool,
        is_pending: impl Fn(&ObjectId) -> bool,
    ) -> Option<u64> {
        let mut evicted = Vec::new();
        let mut next_deadline: Option<u64> = None;

        for (key, slot) in &self.slots {
            let Slot::Imported {
                surface,
                last_used_ns,
                ..
            } = slot
            else {
                continue;
            };

            if is_pending(key) {
                continue;
            }

            let timeout = idle_timeout(*surface, &is_shown);
            let deadline = last_used_ns.saturating_add(timeout);
            if now >= deadline {
                evicted.push(key.clone());
            } else {
                next_deadline = Some(next_deadline.map_or(deadline, |min| min.min(deadline)));
            }
        }

        for key in evicted {
            if let Some(Slot::Imported { client, len, .. }) = self.slots.remove(&key) {
                self.budget.release(&client, len);
            }
        }

        next_deadline.map(|deadline| deadline.saturating_sub(now))
    }

    /// Earliest monotonic deadline when a non-pending pinned SHM import can be evicted.
    pub(super) fn next_idle_deadline(
        &self,
        is_shown: impl Fn(u32) -> bool,
        is_pending: impl Fn(&ObjectId) -> bool,
    ) -> Option<u64> {
        self.slots
            .iter()
            .filter_map(|(key, slot)| match slot {
                Slot::Imported {
                    surface,
                    last_used_ns,
                    ..
                } if !is_pending(key) => {
                    Some(last_used_ns.saturating_add(idle_timeout(*surface, &is_shown)))
                }
                _ => None,
            })
            .min()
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

fn idle_timeout(surface: Option<u32>, is_shown: &impl Fn(u32) -> bool) -> u64 {
    if surface.is_some_and(|id| !is_shown(id)) {
        OFF_WORKSPACE_IDLE_NS
    } else {
        VISIBLE_IDLE_NS
    }
}

/// Whether an image is held at all: eight-bit, and large enough that the CPU copy
/// costs more than keeping the buffer from its client for a frame.
pub(super) fn worth_holding(ten_bit: bool, width: u32, height: u32) -> bool {
    !ten_bit && (u64::from(width) * u64::from(height)).saturating_mul(4) >= MIN_BYTES
}
