//! Which buffers any surface still holds, answered by one scan then by hash lookups.

use crate::state::Surface;
use std::collections::HashSet;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_buffer::WlBuffer;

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
