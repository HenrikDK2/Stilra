//! Cursor images for the KMS cursor plane and the software cursor.
//!
//! The plane alternates between two buffers of the device cursor size
//! (`DRM_CAP_CURSOR_WIDTH` x `DRM_CAP_CURSOR_HEIGHT`, 64x64 when the driver
//! reports none): a shape change writes the hidden one and the next flip shows
//! it. Pointer motion only moves the plane. An image larger than the buffers
//! leaves the plane; the software cursor draws it until a smaller one shows.

use super::buffer::OwnedFramebuffer;
use super::{CursorPlane, Plan, Session, plan::Result};
use crate::backend::sprite::sprite_rect;
use crate::cursor_theme::Image;
use crate::handlers::cursor_shape::Cursor;
use stilra_sys::drm;
use wm_core::layout::Rect;

/// Plane buffer size when the driver reports no cursor capability.
const LEGACY_SIZE: (u32, u32) = (64, 64);

pub(super) struct CursorImages {
    size: (u32, u32),
    fbs: [OwnedFramebuffer; 2],
    maps: [drm::DumbMapping<'static>; 2],
    pitch: usize,
    shown: usize,
    generation: u64,
}

impl CursorImages {
    /// Both plane buffers of `size`, the first showing `image`.
    pub(super) fn new(card: &drm::Card, size: (u32, u32), image: &Image) -> Result<Self> {
        let (first, pitch) = plane_buffer(card, size)?;
        let (second, _) = plane_buffer(card, size)?;

        let mut images = Self {
            size,
            fbs: [first.0, second.0],
            maps: [first.1, second.1],
            pitch,
            shown: 0,
            generation: 0,
        };

        images.write(0, image)?;

        Ok(images)
    }

    /// Framebuffer the plane shows.
    pub(super) fn fb(&self) -> u32 {
        self.fbs[self.shown].id
    }

    /// Plane buffer size in pixels.
    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Whether the plane can show `image` whole.
    pub(super) fn fits(&self, image: &Image) -> bool {
        image.width <= self.size.0 && image.height <= self.size.1
    }

    /// Write `image` to the hidden buffer when `generation` is new.
    pub(super) fn update(&mut self, image: &Image, generation: u64) -> Result<()> {
        if generation == self.generation {
            return Ok(());
        }

        let hidden = self.shown ^ 1;
        self.write(hidden, image)?;
        self.shown = hidden;
        self.generation = generation;

        Ok(())
    }

    fn write(&mut self, index: usize, image: &Image) -> Result<()> {
        let map = &mut self.maps[index];
        let (width, height) = self.size;
        let shown = image.width.min(width) as usize;
        let mut row = vec![0; width as usize * 4];

        for y in 0..height as usize {
            row.fill(0);

            if y < image.height as usize {
                let start = y * image.width as usize;

                for (bytes, pixel) in row
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&image.pixels[start..start + shown])
                {
                    *bytes = pixel.to_le_bytes();
                }
            }

            map.write(y * self.pitch, &row)?;
        }

        Ok(())
    }
}

/// The cursor plane with its properties and images; `None` without a plane or
/// when its buffers cannot be made (software cursor).
pub(super) fn plane(plan: &Plan) -> Result<Option<CursorPlane>> {
    let card = &plan.card;

    let Some(id) = plan.cursor else {
        return Ok(None);
    };

    // Drivers without the capability report 64x64, the legacy cursor size.
    let size = card
        .cursor_size()
        .ok()
        .filter(|size| size.0 > 0 && size.1 > 0)
        .map_or(LEGACY_SIZE, |size| (size.0 as u32, size.1 as u32));

    let Ok(images) = CursorImages::new(card, size, &Image::arrow()) else {
        return Ok(None);
    };

    let prop = |key: &str| -> Result<_> {
        let p = plan
            .props
            .iter()
            .find(|p| p.0 == id && p.1 == key)
            .ok_or("missing cursor property")?;

        Ok(card.scalar_property(p.2)?)
    };

    Ok(Some(CursorPlane {
        id,
        fb: prop("FB_ID")?,
        crtc: prop("CRTC_ID")?,
        x: prop("CRTC_X")?,
        y: prop("CRTC_Y")?,
        images,
        visible: true,
    }))
}

impl CursorPlane {
    /// Whether the plane can show the pointer's current image.
    pub(super) fn fits(&self, cursor: &Cursor) -> bool {
        self.images.fits(cursor.image())
    }

    /// Move the plane to the sprite for a pointer at `pointer`, switching to a
    /// new image first when the cursor changed. Software cursor composition
    /// detaches the plane until a frame can use it again.
    pub(super) fn place(
        &mut self,
        req: &mut drm::AtomicRequest,
        pointer: Rect,
        cursor: &Cursor,
        crtc: u32,
        software: bool,
    ) -> Result<()> {
        if software {
            if self.visible {
                req.set(self.id, &self.fb, 0)?;
                req.set(self.id, &self.crtc, 0)?;
                self.visible = false;
            }

            return Ok(());
        }

        let image = cursor.image();
        let sprite = sprite_rect(pointer, image);
        self.images.update(image, cursor.generation())?;
        // Scanout planning may have detached this plane in the same request.
        req.set(self.id, &self.fb, self.images.fb().into())?;
        req.set(self.id, &self.crtc, crtc.into())?;
        self.visible = true;

        req.set(self.id, &self.x, sprite.x as u64)?;
        req.set(self.id, &self.y, sprite.y as u64)?;

        Ok(())
    }
}

impl Session<'_> {
    /// A new cursor image redraws like a pointer move.
    pub(super) fn note_cursor_image(&mut self, cursor: &Cursor) {
        if cursor.generation() != self.cursor_generation {
            self.cursor_generation = cursor.generation();
            self.cursor_moved = true;
        }
    }

    /// Whether the software cursor draws the pointer this frame: no plane, or an
    /// image larger than the plane buffers. A switch between plane and software
    /// repaints both scanout buffers whole: the sprite is baked into them.
    pub(super) fn cursor_in_software(&mut self, state: &mut crate::state::State) -> bool {
        state
            .profile_capture
            .set_cursor_plane(self.cursor_plane.is_some());

        let Some(plane) = &self.cursor_plane else {
            return true;
        };

        // The plane's ARGB8888 sprite bypasses the SDR-to-PQ transform and would scan
        // out as raw PQ codes: on an HDR output the frame draws the pointer, in the
        // GPU light pass (`render/gpu/cursor.rs`) or, composing on the CPU, as PQ codes.
        // This only says the pointer is not on the plane; it never forces a CPU compose.
        let software = state.profile_capture.software_cursor()
            || !plane.fits(&state.cursor)
            || state.output_color.is_some();

        if software == plane.visible {
            for buffer in &mut self.buffers {
                buffer.damage.add(state.bounds());
            }
        }

        software
    }
}

fn plane_buffer(
    card: &drm::Card,
    size: (u32, u32),
) -> Result<((OwnedFramebuffer, drm::DumbMapping<'static>), usize)> {
    let dumb = card.create_dumb(size.0, size.1, 32)?;
    let pitch = dumb.pitch();

    let fb = OwnedFramebuffer::new(
        card,
        drm::Framebuffer {
            width: size.0,
            height: size.1,
            pixel_format: u32::from_le_bytes(*b"AR24"),
            handles: [dumb.handle(), 0, 0, 0],
            pitches: [pitch, 0, 0, 0],
            ..Default::default()
        },
    )?;

    Ok(((fb, dumb.into_mapping()?), pitch as usize))
}
