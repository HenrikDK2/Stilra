//! Which buffers any surface still holds, answered by one scan then by hash lookups.

use crate::state::Surface;
use std::collections::HashSet;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_buffer::WlBuffer;

/// Answers whether any surface still holds a buffer.
pub(crate) trait Held {
    fn holds(&mut self, buffer: &WlBuffer) -> bool;
}

impl Held for SurfaceHolds<'_> {
    fn holds(&mut self, buffer: &WlBuffer) -> bool {
        SurfaceHolds::holds(self, buffer)
    }
}

/// One release pass's view of the surfaces, built once on the first query into a scratch
/// list of full `ObjectId`s and scanned with `==` (never a lossy key, never "not held" by
/// approximation). Borrows `surfaces`, so nothing can change them while it lives.
pub(crate) struct Snapshot<'a> {
    surfaces: &'a [Surface],
    ids: &'a mut Vec<ObjectId>,
    built: bool,
}

impl<'a> Snapshot<'a> {
    /// `ids` is cleared here, so a list left by an earlier pass is never read.
    pub(crate) fn new(surfaces: &'a [Surface], ids: &'a mut Vec<ObjectId>) -> Self {
        ids.clear();

        Self {
            surfaces,
            ids,
            built: false,
        }
    }

    fn build(&mut self) {
        self.ids.clear();

        for surface in self.surfaces {
            self.ids
                .extend(surface.dma.current.iter().map(Resource::id));
            self.ids.extend(
                surface
                    .dma
                    .queue
                    .iter()
                    .filter_map(|commit| commit.buffer.as_set())
                    .map(Resource::id),
            );

            if let Some(buffer) = surface.sub.as_ref().and_then(|sub| sub.cached_buffer()) {
                self.ids.push(buffer.id());
            }
        }

        // Give back memory a past crowd of buffers left behind.
        if self.ids.capacity() > 4 * self.ids.len().max(16) {
            self.ids.shrink_to(2 * self.ids.len().max(16));
        }

        self.built = true;
    }
}

impl Held for Snapshot<'_> {
    fn holds(&mut self, buffer: &WlBuffer) -> bool {
        if !self.built {
            self.build();
        }

        let id = buffer.id();

        // perf-ok: one id per live surface buffer; a scan beats hashing at this size
        self.ids.contains(&id)
    }
}

/// Buffers held by surfaces (current, queued or cached by a subsurface). The first query
/// scans the surfaces; a second one builds the set, so n queries cost one pass, not n.
pub(crate) struct SurfaceHolds<'a> {
    surfaces: &'a [Surface],
    set: Option<HashSet<ObjectId>>,
    queried: bool,
}

impl<'a> SurfaceHolds<'a> {
    pub(crate) fn new(surfaces: &'a [Surface]) -> Self {
        Self {
            surfaces,
            set: None,
            queried: false,
        }
    }

    pub(crate) fn holds(&mut self, buffer: &WlBuffer) -> bool {
        if !self.queried {
            self.queried = true;

            return self.surfaces.iter().any(|surface| {
                surface.dma.holds(buffer)
                    || surface.sub.as_ref().is_some_and(|sub| sub.caches(buffer))
            });
        }

        let surfaces = self.surfaces;
        let set = self.set.get_or_insert_with(|| {
            let mut set = HashSet::new();

            for surface in surfaces {
                set.extend(surface.dma.current.iter().map(Resource::id));
                set.extend(
                    surface
                        .dma
                        .queue
                        .iter()
                        .filter_map(|commit| commit.buffer.as_set())
                        .map(Resource::id),
                );

                if let Some(buffer) = surface.sub.as_ref().and_then(|sub| sub.cached_buffer()) {
                    set.insert(buffer.id());
                }
            }

            set
        });

        set.contains(&buffer.id())
    }
}

#[cfg(feature = "unit-tests")]
#[path = "linux_dmabuf_held_tests.rs"]
mod tests;
