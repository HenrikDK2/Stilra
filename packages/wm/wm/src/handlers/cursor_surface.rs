//! Client cursor surfaces: `wl_pointer.set_cursor` with a surface shows that
//! surface's shm pixels as the pointer, hotspot and buffer scale included.
//!
//! A surface without a role keeps the pixels of its last shm buffer (cursor
//! candidates are small and rare), so `set_cursor` may come before or after the
//! surface commits. A commit of the shown cursor surface updates the pointer.

use super::Buffer;
use super::protocol_trace::ProtocolEvent;
use crate::cursor_theme::Image;
use crate::scale::Scale;
use crate::state::State;
use crate::trace::Event;
use std::rc::Rc;
use wayland_server::Resource;
use wayland_server::protocol::{wl_pointer, wl_surface::WlSurface};

/// Largest cursor buffer side kept; bigger buffers are not cursors.
const MAX_SIDE: i32 = 256;

/// What the focused client asked the pointer to show.
#[derive(Clone)]
pub(crate) struct Source {
    /// The cursor surface; `None` hides the cursor.
    pub surface: Option<WlSurface>,
    /// Pointer position inside the surface, logical units.
    pub hotspot: (i32, i32),
}

/// Pixels of a role-less surface's last shm buffer.
pub(crate) struct CursorPixels {
    image: Rc<Image>,
    buffer_scale: i32,
}

impl CursorPixels {
    /// The sprite for output `scale`: buffer pixels resampled by
    /// `scale / buffer_scale`, hotspot converted from logical units.
    fn sprite(&self, hotspot: (i32, i32), scale: Scale) -> Image {
        let units = scale.units_120() / self.buffer_scale.max(1) as u32;
        let mut image = self.image.scaled(units.max(1));
        let clamp = |logical: i32, side: u32| scale.to_physical(logical).clamp(0, side as i32 - 1);
        image.hotspot = (
            clamp(hotspot.0, image.width) as u32,
            clamp(hotspot.1, image.height) as u32,
        );

        image
    }
}

/// A fully transparent pixel: the cursor a client hides with a null surface.
fn transparent() -> Image {
    Image {
        width: 1,
        height: 1,
        hotspot: (0, 0),
        pixels: vec![0],
    }
}

/// Copies an shm buffer into a cursor image; premultiplied ARGB, opaque when the
/// format has no alpha. `None` for unreadable or oversized buffers.
fn read(buffer: &Buffer) -> Option<Rc<Image>> {
    let side = 0..=MAX_SIDE;

    if !side.contains(&buffer.w) || !side.contains(&buffer.h) || buffer.ten_bit {
        return None;
    }

    let (width, height) = (buffer.w as usize, buffer.h as usize);
    let mut bytes = vec![0; width * height * 4];

    if !buffer.map.copy_rows(
        buffer.offset,
        buffer.stride,
        &mut bytes,
        width * 4,
        width * 4,
        height,
    ) {
        return None;
    }

    let opaque = if buffer.alpha { 0 } else { 0xff00_0000 };
    let pixels = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u32::from_le_bytes(*pixel) | opaque)
        .collect();

    Some(Rc::new(Image {
        width: width as u32,
        height: height as u32,
        hotspot: (0, 0),
        pixels,
    }))
}

impl State {
    /// `wl_pointer.set_cursor` from the client under the pointer. Recorded in
    /// the trace for tests.
    pub(crate) fn pointer_set_cursor(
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

        self.cursor.source = Some(Source { surface, hotspot });
        self.apply_client_cursor();
    }

    /// Shows the requested cursor surface. A surface that has not committed
    /// pixels yet changes nothing until it does.
    pub(crate) fn apply_client_cursor(&mut self) {
        let Some(source) = self.cursor.source.clone() else {
            return;
        };

        let image = match &source.surface {
            None => transparent(),
            Some(object) => {
                let Some(pixels) = self
                    .surfaces
                    .iter()
                    .find(|s| s.obj == *object)
                    .and_then(|s| s.cursor_pixels.as_ref())
                else {
                    return;
                };

                pixels.sprite(source.hotspot, self.cursor.scale())
            }
        };

        let under_hotspot =
            image.pixels[(image.hotspot.1 * image.width + image.hotspot.0) as usize];
        let event = ProtocolEvent::CursorSurface {
            pixel: under_hotspot,
            size: (image.width, image.height),
            hotspot: image.hotspot,
        };

        if self.cursor.show_client(image) {
            self.trace.push(Event::Protocol(event));
        }
    }

    /// At a surface commit: keeps the pixels of a role-less surface and
    /// refreshes the pointer when this is the cursor surface.
    pub(crate) fn commit_cursor_surface(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];

        if surface.has_role() {
            return;
        }

        let buffer_scale = surface.scaling.pending.buffer_scale;

        match &surface.pending {
            Some(Some(buffer)) => {
                surface.cursor_pixels =
                    buffer
                        .data::<Buffer>()
                        .and_then(read)
                        .map(|image| CursorPixels {
                            image,
                            buffer_scale,
                        });
            }
            Some(None) => surface.cursor_pixels = None,
            None => {
                if let Some(pixels) = &mut surface.cursor_pixels {
                    pixels.buffer_scale = buffer_scale;
                }
            }
        }

        let shown = self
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
