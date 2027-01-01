//! Client cursor surfaces: `wl_pointer.set_cursor` with a surface shows that
//! surface's pixels (shm or dma-buf) as the pointer, hotspot,
//! viewport, transform and buffer scale included.
//!
//! A surface without a role keeps the pixels of its last buffer (cursor
//! candidates are small and rare), so `set_cursor` may come before or after the
//! surface commits. A commit of the shown cursor surface updates the pointer.

use crate::cursor_theme::Image;
use crate::render::planes::scene::PlanesSceneState as _;
use crate::state::contracts::SeatCursorShapeState as _;
use crate::state::{State, Surface};
use crate::trace::Event;
use crate::trace::protocol::ProtocolEvent;
use crate::window_management::window::WindowSurface as _;
use wayland_server::Resource;
use wayland_server::protocol::wl_pointer;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_buffer::dmabuf;
use wm_input::cursor::Source;

mod pixels;
use pixels::read_cursor;
pub(crate) use pixels::{CursorPixels, candidate};

/// A fully transparent pixel: the cursor a client hides with a null surface.
fn transparent() -> Image {
    Image {
        width: 1,
        height: 1,
        hotspot: (0, 0),
        pixels: vec![0],
    }
}

/// Loads cursor images for the scale of the output under the pointer.
pub(crate) fn follow_cursor_scale(state: &mut State) {
    let index = crate::output::outputs::output_at(state, state.pointer.hover.position);
    let scale = state.outputs[index].scale;

    if scale == state.pointer.cursor.scale() {
        return;
    }

    let client_cursor = state.pointer.cursor.source.clone();
    state.pointer.cursor.set_scale(scale);

    if client_cursor.is_some() {
        state.pointer.cursor.source = client_cursor;
        state.apply_client_cursor();
    }
}

/// `State` operations of this module.
pub(crate) trait CursorSurfaceStateOps {
    /// `wl_pointer.set_cursor` from the client under the pointer. Recorded in
    /// the trace for tests.
    fn pointer_set_cursor(
        &mut self,
        pointer: &wl_pointer::WlPointer,
        surface: Option<WlSurface>,
        hotspot: (i32, i32),
    );

    /// Shows the requested cursor surface. A surface that has not committed
    /// pixels yet changes nothing until it does.
    fn apply_client_cursor(&mut self);

    /// At a surface commit: keeps the pixels of a role-less surface and
    /// refreshes the pointer when this is the cursor surface.
    fn commit_cursor_surface(&mut self, index: usize);
}

impl CursorSurfaceStateOps for State {
    fn pointer_set_cursor(
        &mut self,
        pointer: &wl_pointer::WlPointer,
        surface: Option<WlSurface>,
        hotspot: (i32, i32),
    ) {
        if !self.pointer_focused(pointer) {
            return;
        }

        let kind = if surface.is_some() {
            "surface"
        } else {
            "hidden"
        };

        self.trace
            .push(Event::Protocol(ProtocolEvent::PointerCursor(kind)));

        self.pointer.cursor.source = Some(Source { surface, hotspot });
        self.apply_client_cursor();
    }

    fn apply_client_cursor(&mut self) {
        let Some(source) = self.pointer.cursor.source.clone() else {
            return;
        };

        // Only the client under the pointer draws it.
        if let Some(object) = &source.surface
            && !self
                .pointer
                .hover
                .over
                .as_ref()
                .is_some_and(|over| over.id().same_client_as(&object.id()))
        {
            return;
        }

        let image = match &source.surface {
            None => transparent(),
            Some(object) => {
                let Some((pixels, xwayland)) = self
                    .surfaces
                    .iter()
                    .find(|s| s.obj == *object)
                    .and_then(|s| {
                        s.image
                            .cursor_pixels
                            .as_ref()
                            .map(|pixels| (pixels, s.x.client.is_some()))
                    })
                else {
                    return;
                };

                let scale = if xwayland {
                    self.xscale()
                } else {
                    self.pointer.cursor.scale()
                };
                let Some(sprite) = pixels.sprite(source.hotspot, scale) else {
                    return;
                };

                sprite
            }
        };

        let under_hotspot =
            image.pixels[(image.hotspot.1 * image.width + image.hotspot.0) as usize];
        let event = ProtocolEvent::CursorSurface {
            pixel: under_hotspot,
            size: (image.width, image.height),
            hotspot: image.hotspot,
        };

        if self.pointer.cursor.show_client(image) {
            self.cursor_image_changed();
            self.trace.push(Event::Protocol(event));
        }
    }

    fn commit_cursor_surface(&mut self, index: usize) {
        const MAX_CLIENT_CURSOR_BYTES: usize = 8 * 1024 * 1024;

        let surface = &mut self.surfaces[index];

        if surface.has_role() {
            return;
        }

        match &surface.staged.buffer {
            wm_buffer::staged::Update::Set(buffer) => {
                surface.image.cursor_pixels = read_cursor(surface, buffer);

                // Only the copied pixels can outlive a role-less commit.
                if buffer.data::<dmabuf::Image>().is_some() {
                    self.sync.release.retire(Some(buffer.clone()));
                }

                self.trim_client_cursor_cache(index, MAX_CLIENT_CURSOR_BYTES);
            }
            wm_buffer::staged::Update::Clear => surface.image.cursor_pixels = None,
            wm_buffer::staged::Update::Preserve => {
                if let Some(pixels) = &mut surface.image.cursor_pixels {
                    pixels.set_geometry(surface.scaling.pending);
                }
            }
        }

        let shown = self
            .pointer
            .cursor
            .source
            .as_ref()
            .and_then(|source| source.surface.as_ref())
            .is_some_and(|object| *object == self.surfaces[index].obj);

        if shown {
            self.apply_client_cursor();
        }
    }
}

trait CursorSurfaceStateLocal {
    fn trim_client_cursor_cache(&mut self, keep_index: usize, limit: usize);
}

impl CursorSurfaceStateLocal for State {
    fn trim_client_cursor_cache(&mut self, keep_index: usize, limit: usize) {
        let keep_id = self.surfaces[keep_index].obj.id();
        let active = self
            .pointer
            .cursor
            .source
            .as_ref()
            .and_then(|source| source.surface.as_ref())
            .map(Resource::id);
        let mut total: usize = self
            .surfaces
            .iter()
            .filter(|surface| surface.obj.id().same_client_as(&keep_id))
            .filter_map(|surface| surface.image.cursor_pixels.as_ref())
            .map(CursorPixels::bytes)
            .sum();

        if total <= limit {
            return;
        }

        for (index, surface) in self.surfaces.iter_mut().enumerate() {
            if total <= limit {
                break;
            }

            if index == keep_index
                || !surface.obj.id().same_client_as(&keep_id)
                || active.as_ref().is_some_and(|id| *id == surface.obj.id())
            {
                continue;
            }

            if let Some(evicted) = surface.image.cursor_pixels.take() {
                total = total.saturating_sub(evicted.bytes());
            }
        }
    }
}

/// `Surface` operations of this module.
pub(crate) trait CursorSurfaceSurfaceOps {
    /// A client may attach pixels before giving a surface its subsurface role.
    /// Restore the snapshot since the original buffer has already been released.
    fn inherit_roleless_pixels(&mut self);
}

impl CursorSurfaceSurfaceOps for Surface {
    fn inherit_roleless_pixels(&mut self) {
        let Some(image) = self
            .image
            .cursor_pixels
            .take()
            .and_then(|snapshot| snapshot.placed(self.scale))
        else {
            return;
        };

        self.image.w = image.width as i32;
        self.image.h = image.height as i32;
        self.image.pixels = crate::state::PixelStorage::new(image.pixels.len() * 4);

        for (target, pixel) in self
            .image
            .pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&image.pixels)
        {
            *target = pixel.to_le_bytes();
        }

        self.image.alpha = true;
        self.image.solid_rows.resize(self.image.h as usize, None);
        self.mapped = true;
        self.map_generation += 1;
        self.refresh_geometry();
    }
}
