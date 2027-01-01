//! The cursor plane: its properties, what it shows and where a frame places it.
use super::{CursorImages, PROBES, sanitize_cursor_size};
use stilra_sys_display::drm;
use wm_core_api::{layout::Rect, sprite::sprite_rect};
use wm_input::{cursor::Cursor, cursor_theme::Image};
use wm_kms_plan::plan::{Plan, Result};
use wm_kms_scanout::scanout::request;
use wm_view_model::output_color::OutputColor;

#[derive(Default)]
pub struct FlipState {
    pub shown: usize,
    pub generation: u64,
    /// Output codes of [`PROBES`] the shown sprite was encoded for; `None` is raw SDR.
    pub encoded: Option<[u32; PROBES.len()]>,
    /// Next buffer staged for the in-flight atomic commit, applied on commit success.
    pub pending: Option<(usize, u64, Option<[u32; PROBES.len()]>)>,
}

impl FlipState {
    pub fn stage(&mut self, generation: u64, key: Option<[u32; PROBES.len()]>) -> Option<usize> {
        if generation == self.generation && key == self.encoded {
            self.pending = None;
            return None;
        }

        let hidden = self.shown ^ 1;
        self.pending = Some((hidden, generation, key));
        Some(hidden)
    }

    pub fn committed(&mut self, ok: bool) {
        if let Some((hidden, generation, key)) = self.pending.take()
            && ok
        {
            self.shown = hidden;
            self.generation = generation;
            self.encoded = key;
        }
    }
}

pub fn commit_plane_visibility(
    visible: &mut bool,
    pending_visible: &mut Option<bool>,
    flip_stale: &mut bool,
    ok: bool,
    bypassed_flip: bool,
) {
    if ok {
        if let Some(next) = pending_visible.take() {
            *visible = next;
        }
        *flip_stale = bypassed_flip;
    } else {
        *pending_visible = None;
        *flip_stale = true;
    }
}

pub struct CursorPlane {
    pub id: u32,
    pub fb: drm::ScalarProperty,
    pub crtc: drm::ScalarProperty,
    pub x: drm::ScalarProperty,
    pub y: drm::ScalarProperty,
    pub images: CursorImages,
    /// Reused across cursor-only flips so updating properties is allocation-free.
    pub request: drm::AtomicRequest,
    /// The plane shows the cursor; false while the software cursor draws an image too large for it.
    pub visible: bool,
    /// Visibility staged for the in-flight atomic commit, applied only on commit success.
    pub pending_visible: Option<bool>,
    /// Set when a commit bypassed `self.flip` or failed, so `self.flip` must rewrite cursor props.
    pub flip_stale: bool,
}

/// The cursor plane with its properties and images; `None` without a plane or
/// when its buffers cannot be made (software cursor).
pub fn plane(plan: &Plan) -> Result<Option<CursorPlane>> {
    let card = &plan.card;

    let Some(id) = plan.cursor else {
        return Ok(None);
    };

    // Drivers without the capability report 64x64, the legacy cursor size.
    let size = sanitize_cursor_size(card.cursor_size().ok());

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
        request: card.atomic_request(),
        visible: true,
        pending_visible: None,
        flip_stale: true,
    }))
}

/// Where and how one frame shows the pointer.
pub struct Target<'a> {
    /// In pixels of this display.
    pub pointer: Rect,
    pub crtc: u32,
    /// The frame draws the pointer itself or has none; the plane detaches.
    pub hidden: bool,
    /// HDR output colour the sprite is pre-encoded for.
    pub color: Option<&'a OutputColor>,
}

impl CursorPlane {
    /// Whether the plane can show the pointer's current image.
    pub fn fits(&self, cursor: &Cursor) -> bool {
        self.images.fits(cursor.image())
    }

    /// Move the plane to the sprite for a pointer at `pointer`, switching to a
    /// new image first when the cursor changed. Software cursor composition
    /// detaches the plane until a frame can use it again.
    pub fn place(
        &mut self,
        req: &mut drm::AtomicRequest,
        target: Target<'_>,
        cursor: &Cursor,
    ) -> Result<()> {
        let Target {
            pointer,
            crtc,
            hidden,
            color,
        } = target;

        if hidden {
            if self.visible || self.flip_stale {
                req.set(self.id, &self.fb, 0)?;
                req.set(self.id, &self.crtc, 0)?;
            }
            self.pending_visible = Some(false);

            return Ok(());
        }

        let image = cursor.image();
        let sprite = sprite_rect(pointer, image);
        let fb = self.images.update(image, cursor.generation(), color)?;
        // Scanout planning may have detached this plane in the same request.
        req.set(self.id, &self.fb, fb.into())?;
        req.set(self.id, &self.crtc, crtc.into())?;
        self.pending_visible = Some(true);

        req.set(self.id, &self.x, sprite.x as u64)?;
        req.set(self.id, &self.y, sprite.y as u64)?;

        Ok(())
    }

    /// Fills the plane's own request, for a flip that changes nothing else.
    pub fn stage_alone(&mut self, target: &Target<'_>, cursor: &Cursor) -> Result<()> {
        let image = cursor.image();
        let frame = cursor_only_frame(target, image, || {
            self.images.update(image, cursor.generation(), target.color)
        })?;
        let Some(frame) = frame else {
            self.request.set(self.id, &self.fb, 0)?;
            self.request.set(self.id, &self.crtc, 0)?;
            self.pending_visible = Some(false);
            return Ok(());
        };

        self.request.set(self.id, &self.fb, frame.fb.into())?;
        self.request.set(self.id, &self.crtc, target.crtc.into())?;
        self.request.set(self.id, &self.x, frame.rect.x as u64)?;
        self.request.set(self.id, &self.y, frame.rect.y as u64)?;
        self.pending_visible = Some(true);

        Ok(())
    }

    /// Finalizes staged cursor buffer and visibility state after an atomic commit.
    pub fn committed(&mut self, ok: bool, bypassed_flip: bool) {
        self.images.committed(ok);
        commit_plane_visibility(
            &mut self.visible,
            &mut self.pending_visible,
            &mut self.flip_stale,
            ok,
            bypassed_flip,
        );
    }
}

pub fn cursor_only_frame(
    target: &Target<'_>,
    image: &Image,
    stage: impl FnOnce() -> Result<u32>,
) -> Result<Option<request::CursorImage>> {
    if target.hidden {
        return Ok(None);
    }

    Ok(Some(request::CursorImage {
        fb: stage()?,
        rect: sprite_rect(target.pointer, image),
    }))
}
