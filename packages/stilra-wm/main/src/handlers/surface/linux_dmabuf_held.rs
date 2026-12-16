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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::single_pixel_buffer::SolidPixel;
    use wayland_server::protocol::{wl_subsurface::WlSubsurface, wl_surface::WlSurface};

    /// Buffers held through `dma.current`, a subsurface cache, or nowhere must answer like
    /// `dma.holds || sub.caches`, on the scanning first query and on the set-backed later ones.
    #[test]
    fn answers_match_dma_holds_or_sub_caches() {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        let handle = display.handle();
        let (server, _stream) = std::os::unix::net::UnixStream::pair().unwrap();
        let origin = crate::capture::policy::Origin::new(&server, &state.policy);
        let client = handle
            .clone()
            .insert_client(server, std::sync::Arc::new(origin))
            .unwrap();
        let buffer = |id| {
            client
                .create_resource::<WlBuffer, SolidPixel, crate::state::State>(
                    &handle,
                    id,
                    SolidPixel([0; 4]),
                )
                .unwrap()
        };
        let surface = |id| {
            client
                .create_resource::<WlSurface, (), crate::state::State>(&handle, id, ())
                .unwrap()
        };
        let (current, cached, free) = (buffer(1), buffer(2), buffer(3));
        let (first, second) = (surface(4), surface(5));
        let role = client
            .create_resource::<WlSubsurface, WlSurface, crate::state::State>(
                &handle,
                6,
                second.clone(),
            )
            .unwrap();

        state.new_surface(first);
        state.new_surface(second.clone());
        state.surfaces[0].dma.current = Some(current.clone());
        state.surfaces[1].sub = Some(Box::new(crate::handlers::Subsurface::caching(
            role,
            state.surfaces[0].obj.clone(),
            cached.clone(),
        )));

        let expected = |buffer: &WlBuffer| {
            state.surfaces.iter().any(|s| {
                s.dma.holds(buffer) || s.sub.as_ref().is_some_and(|sub| sub.caches(buffer))
            })
        };
        let all = [&current, &cached, &free];
        assert_eq!(all.map(expected), [true, true, false]);

        for query in all {
            // A fresh instance answers its first query by scanning.
            assert_eq!(
                SurfaceHolds::new(&state.surfaces).holds(query),
                expected(query)
            );
        }

        // Later queries come from the set built on the second one.
        let mut holds = SurfaceHolds::new(&state.surfaces);
        assert!(holds.holds(&free) == expected(&free));

        for query in all {
            assert_eq!(holds.holds(query), expected(query));
        }
    }
}
