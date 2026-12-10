//! The udmabuf import of each client buffer, and what bounds them.
use crate::handlers::Buffer;
use crate::render::gpu::shm_import::ShmImport;
use std::collections::HashMap;
use std::os::fd::AsFd;
use stilra_sys::shm_dmabuf::{self, Budget, CLIENT_PIN_LIMIT, Layout, Limits, TOTAL_PIN_LIMIT};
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
enum Slot {
    Seen(Seen),
    Imported {
        source: ShmSource,
        offset: usize,
        client: ClientId,
        /// Pinned bytes, charged to `client`.
        len: u64,
    },
    /// The kernel or the device refused it; it copies on the CPU for good.
    Refused,
}

pub(super) struct Imports {
    slots: HashMap<ObjectId, Slot>,
    budget: Budget<ClientId>,
    /// Largest dma-buf the udmabuf driver creates.
    limit: u64,
}

impl Default for Imports {
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            budget: Budget::new(LIMITS),
            limit: shm_dmabuf::size_limit(),
        }
    }
}

impl Imports {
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
    pub(super) fn expects(&mut self, resource: &WlBuffer) -> bool {
        let key = resource.id();

        let seen = match self.slots.get(&key) {
            Some(Slot::Imported { .. }) => return true,
            Some(Slot::Refused) => return false,
            Some(Slot::Seen(seen)) => Some(*seen),
            None => None,
        };

        let Some((_, layout, client)) = Self::candidate(resource) else {
            return false;
        };

        let (seen, import) = Seen::again(seen, true);

        self.slots.insert(key, Slot::Seen(seen));

        // A client at its limits keeps its copies off the loop.
        import
            && shm_dmabuf::admit(&layout, self.limit).is_ok_and(|(_, len)| {
                self.budget.allows(&client, len) || self.budget.crowding(&client, len).is_some()
            })
    }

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
        let ShmImport::Udmabuf(device) = import else {
            return None;
        };

        let key = resource.id();

        let seen = match self.slots.get(&key) {
            Some(Slot::Imported { source, offset, .. }) => return Some((source.clone(), *offset)),
            Some(Slot::Refused) => return None,
            Some(Slot::Seen(seen)) => Some(*seen),
            None => None,
        };

        let (buffer, layout, client) = Self::candidate(resource)?;
        let (seen, import) = Seen::again(seen, false);

        self.slots.insert(key.clone(), Slot::Seen(seen));

        if !import {
            return None;
        }

        let Ok((_, len)) = shm_dmabuf::admit(&layout, self.limit) else {
            self.slots.insert(key, Slot::Refused);

            return None;
        };

        // Limits can free up later: the buffer stays seen, not refused.
        let crowding = self.budget.crowding(&client, len);

        if !(self.budget.allows(&client, len) || crowding.is_some())
            || !self.budget.start(&client, now)
        {
            return None;
        }

        // The totals are spent and this client is owed a share: the heaviest gives
        // up an import, which copies on the CPU until it is imported again. A hold
        // or frame still using that import keeps its pages until it is done.
        if let Some(heaviest) = crowding {
            self.evict(&heaviest);

            if !self.budget.allows(&client, len) {
                return None;
            }
        }

        let imported = shm_dmabuf::wrap_image(device, buffer.file.as_fd(), &layout, self.limit)
            .and_then(|range| {
                let source = canvas.import_shm_source(range.dmabuf.as_fd(), range.len)?;

                Ok((source, range.offset as usize, range.len))
            });

        let Ok((source, offset, len)) = imported else {
            self.slots.insert(key, Slot::Refused);

            return None;
        };

        if !self.budget.charge(&client, len) {
            return None;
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

        Some((source, offset))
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
