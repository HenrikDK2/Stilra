//! Client cursor surfaces: `wl_pointer.set_cursor` with a surface shows that
//! surface's pixels (shm or dma-buf) as the pointer, hotspot and
//! buffer scale included.
//!
//! A surface without a role keeps the pixels of its last buffer (cursor
//! candidates are small and rare), so `set_cursor` may come before or after the
//! surface commits. A commit of the shown cursor surface updates the pointer.

use crate::cursor_theme::Image;
use crate::handlers::protocol_trace::ProtocolEvent;
use crate::handlers::{Buffer, linux_dmabuf as dmabuf};
use crate::scale::Scale;
use crate::state::{State, Surface};
use crate::trace::Event;
use std::os::fd::AsFd;
use std::rc::Rc;
use stilra_sys_dmabuf::dmabuf::{Access, sync_end, sync_start};
use wayland_server::Resource;
use wayland_server::protocol::{wl_buffer::WlBuffer, wl_pointer, wl_surface::WlSurface};

/// Largest cursor buffer side kept; bigger buffers are not cursors.
const MAX_SIDE: i32 = 512;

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
    pub(crate) image: Rc<Image>,
    buffer_scale: i32,
}

impl CursorPixels {
    #[cfg(feature = "unit-tests")]
    pub(crate) fn test(image: Image) -> Self {
        Self {
            image: Rc::new(image),
            buffer_scale: 1,
        }
    }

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

/// Builds the sprite from shm, mapped dma-buf or a completed GPU copy.
fn read(surface: &Surface, buffer: &WlBuffer) -> Option<Rc<Image>> {
    if let Some(shm) = buffer.data::<Buffer>() {
        return read_shm(shm);
    }

    if let Some(pixel) = buffer.data::<crate::handlers::surface::single_pixel_buffer::SolidPixel>()
    {
        return Some(image_from(&pixel.0, 1, 1, true));
    }

    let dma = buffer.data::<dmabuf::Image>()?;

    if dma.map.is_some() {
        return read_dmabuf(dma);
    }

    if !candidate(surface, dma) {
        return None;
    }

    let copy = surface.dma.active_copy.as_ref()?;
    let width = dma.width as usize;
    let height = dma.height as usize;
    let bytes = copy.pixels().ok()??.get(..width * height * 4)?;

    Some(image_from(bytes, width, height, dma.alpha()))
}

pub(crate) fn candidate(surface: &Surface, image: &dmabuf::Image) -> bool {
    !surface.has_role()
        && fits(image.width, image.height)
        && !image.inverted
        && matches!(&image.format, b"AR24" | b"XR24")
}

fn read_shm(buffer: &Buffer) -> Option<Rc<Image>> {
    if !fits(buffer.w, buffer.h) || buffer.ten_bit {
        return None;
    }

    let (width, height) = (buffer.w as usize, buffer.h as usize);
    let map = buffer.read_mapping().ok()?;
    let mut bytes = vec![0; width * height * 4];

    let copied = map.copy_rows(
        buffer.offset,
        buffer.stride,
        &mut bytes,
        width * 4,
        width * 4,
        height,
    );

    copied.then(|| image_from(&bytes, width, height, buffer.alpha))
}

/// ARGB8888 or XRGB8888 dma-buf with a CPU mapping, read under dma-buf read sync.
fn read_dmabuf(image: &dmabuf::Image) -> Option<Rc<Image>> {
    let supported = matches!(&image.format, b"AR24" | b"XR24");

    if !supported || image.inverted || !fits(image.width, image.height) {
        return None;
    }

    let map = image.map.as_ref()?;
    let (width, height) = (image.width as usize, image.height as usize);
    let mut bytes = vec![0; width * height * 4];

    sync_start(image.fd.as_fd(), Access::Read).ok()?;
    let copied = map.copy_rows(
        image.offset,
        image.stride,
        &mut bytes,
        width * 4,
        width * 4,
        height,
    );
    let synced = sync_end(image.fd.as_fd(), Access::Read);

    (copied && synced.is_ok()).then(|| image_from(&bytes, width, height, image.format[0] == b'A'))
}

fn fits(width: i32, height: i32) -> bool {
    let side = 1..=MAX_SIDE;

    side.contains(&width) && side.contains(&height)
}

fn image_from(bytes: &[u8], width: usize, height: usize, alpha: bool) -> Rc<Image> {
    let opaque = if alpha { 0 } else { 0xff00_0000 };
    let pixels = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u32::from_le_bytes(*pixel) | opaque)
        .collect();

    Rc::new(Image {
        width: width as u32,
        height: height as u32,
        hotspot: (0, 0),
        pixels,
    })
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

        // Only the client under the pointer draws it.
        if let Some(object) = &source.surface
            && !self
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
                        s.cursor_pixels
                            .as_ref()
                            .map(|pixels| (pixels, s.x.client.is_some()))
                    })
                else {
                    return;
                };

                pixels.sprite(
                    source.hotspot,
                    if xwayland {
                        self.xscale()
                    } else {
                        self.cursor.scale()
                    },
                )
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
            self.cursor_image_changed();
            self.trace.push(Event::Protocol(event));
        }
    }

    /// At a surface commit: keeps the pixels of a role-less surface and
    /// refreshes the pointer when this is the cursor surface.
    pub(crate) fn commit_cursor_surface(&mut self, index: usize) {
        const MAX_CLIENT_CURSOR_BYTES: usize = 8 * 1024 * 1024;

        let surface = &mut self.surfaces[index];

        if surface.has_role() {
            return;
        }

        let buffer_scale = surface.scaling.pending.buffer_scale;

        match &surface.pending {
            crate::handlers::staged::Update::Set(buffer) => {
                surface.cursor_pixels = read(surface, buffer).map(|image| CursorPixels {
                    image,
                    buffer_scale,
                });

                // Only the copied pixels can outlive a role-less commit.
                if buffer.data::<dmabuf::Image>().is_some() {
                    self.dma_release.retire(Some(buffer.clone()));
                }

                self.trim_client_cursor_cache(index, MAX_CLIENT_CURSOR_BYTES);
            }
            crate::handlers::staged::Update::Clear => surface.cursor_pixels = None,
            crate::handlers::staged::Update::Preserve => {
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

    fn trim_client_cursor_cache(&mut self, keep_index: usize, limit: usize) {
        let keep_id = self.surfaces[keep_index].obj.id();
        let active = self
            .cursor
            .source
            .as_ref()
            .and_then(|source| source.surface.as_ref())
            .map(Resource::id);
        let mut total: usize = self
            .surfaces
            .iter()
            .filter(|surface| surface.obj.id().same_client_as(&keep_id))
            .filter_map(|surface| surface.cursor_pixels.as_ref())
            .map(|pixels| pixels.image.pixels.len() * 4)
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

            if let Some(evicted) = surface.cursor_pixels.take() {
                total = total.saturating_sub(evicted.image.pixels.len() * 4);
            }
        }
    }
}

impl Surface {
    /// A client may attach pixels before giving a surface its subsurface role.
    /// Restore the snapshot since the original buffer has already been released.
    pub(crate) fn inherit_roleless_pixels(&mut self) {
        let Some(snapshot) = self.cursor_pixels.take() else {
            return;
        };

        let image = snapshot.image;
        self.image_w = image.width as i32;
        self.image_h = image.height as i32;
        self.pixels = crate::state::PixelStorage::new(image.pixels.len() * 4);

        for (target, pixel) in self
            .pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&image.pixels)
        {
            *target = pixel.to_le_bytes();
        }

        self.alpha = true;
        self.solid_rows.resize(self.image_h as usize, None);
        self.mapped = true;
        self.map_generation += 1;
        self.refresh_geometry();
    }
}
