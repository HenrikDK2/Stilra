//! What a cursor candidate last committed: its pixels, and how the surface shows them.

use crate::cursor_theme::Image;
use crate::handlers::{Buffer, linux_dmabuf as dmabuf};
use crate::scale::{
    Scale,
    resample::{Source, resample},
    surface::{Geometry, Invalid, Placement},
};
use crate::state::Surface;
use std::os::fd::AsFd;
use std::rc::Rc;
use stilra_sys_dmabuf::dmabuf::{Access, sync_end, sync_start};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Largest cursor buffer side kept; bigger buffers are not cursors.
const MAX_SIDE: i32 = 512;

/// Pixels of a role-less surface's last buffer and how the surface shows them.
pub(crate) struct CursorPixels {
    image: Rc<Image>,
    geometry: Geometry,
}

impl CursorPixels {
    #[cfg(feature = "unit-tests")]
    pub(crate) fn test(image: Image) -> Self {
        Self {
            image: Rc::new(image),
            geometry: Geometry::default(),
        }
    }

    /// The pixels of `surface`'s newly attached `buffer`, if a cursor can show them.
    pub(super) fn read(surface: &Surface, buffer: &WlBuffer) -> Option<Self> {
        read(surface, buffer).map(|image| Self {
            image,
            geometry: surface.scaling.pending,
        })
    }

    pub(super) fn set_geometry(&mut self, geometry: Geometry) {
        self.geometry = geometry;
    }

    pub(super) fn bytes(&self) -> usize {
        self.image.pixels.len() * 4
    }

    /// The surface at output `scale`, viewport, transform and buffer scale included.
    /// `None` when its geometry does not fit the buffer or a cursor.
    pub(super) fn placed(&self, scale: Scale) -> Option<Image> {
        let size = (self.image.width as i32, self.image.height as i32);
        let placement = match self.geometry.place(size, scale) {
            Err(Invalid::BufferSize) => self.rounded(size).place(size, scale),
            placed => placed,
        }
        .ok()
        .filter(|placement| fits(placement.logical.0, placement.logical.1))?;

        let (width, height) = placement.physical;
        let (width, height) = (width.max(1), height.max(1));
        let placement = Placement {
            physical: (width, height),
            ..placement
        };
        let pixels = if placement.is_identity(size) {
            self.image.pixels.clone()
        } else {
            let bytes: Vec<u8> = self
                .image
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_le_bytes())
                .collect();
            let source = Source {
                pixels: &bytes,
                width: size.0,
                height: size.1,
                ten_bit: false,
            };
            let mut target = vec![0; width as usize * height as usize * 4];
            resample(&source, &placement, &mut target, (0, 0, width, height));
            pixels_from(&target, 0)
        };

        Some(Image {
            width: width as u32,
            height: height as u32,
            hotspot: (0, 0),
            pixels,
        })
    }

    /// The geometry for a buffer that is no multiple of its scale: the nearest smaller size.
    fn rounded(&self, (width, height): (i32, i32)) -> Geometry {
        let factor = self.geometry.buffer_scale.max(1);

        Geometry {
            buffer_scale: 1,
            source: None,
            destination: Some(((width / factor).max(1), (height / factor).max(1))),
            ..self.geometry
        }
    }

    /// The sprite for output `scale`, hotspot converted from logical units.
    pub(super) fn sprite(&self, hotspot: (i32, i32), scale: Scale) -> Option<Image> {
        let mut image = self.placed(scale)?;
        let clamp = |logical: i32, side: u32| scale.to_physical(logical).clamp(0, side as i32 - 1);
        image.hotspot = (
            clamp(hotspot.0, image.width) as u32,
            clamp(hotspot.1, image.height) as u32,
        );

        Some(image)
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

    Rc::new(Image {
        width: width as u32,
        height: height as u32,
        hotspot: (0, 0),
        pixels: pixels_from(bytes, opaque),
    })
}

fn pixels_from(bytes: &[u8], opaque: u32) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u32::from_le_bytes(*pixel) | opaque)
        .collect()
}
