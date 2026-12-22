//! The cursor plane: its properties, what it shows and where a frame places it.
use super::{CursorImages, flip::commit_plane_visibility, sanitize_cursor_size};
use crate::{
    backend::{
        kms::{Plan, plan::Result},
        sprite::sprite_rect,
    },
    cursor_theme::Image,
    handlers::cursor_shape::Cursor,
    render::output_color::OutputColor,
};
use stilra_sys_display::drm;
use wm_core::layout::Rect;

/// The pointer as this display shows it.
pub(in crate::backend::kms) struct Pointer {
    pub rect: Rect,
    pub plane: Option<CursorPlane>,
    pub moved: bool,
    /// `Cursor::generation` of the image drawn last.
    pub generation: u64,
    /// The flip in flight moves only the cursor plane; its scanout queue is untouched.
    pub flip: Option<u64>,
}

impl Pointer {
    pub(in crate::backend::kms) fn new(plane: Option<CursorPlane>) -> Self {
        Self {
            rect: Rect::new(0, 0, 12, 20),
            plane,
            moved: false,
            generation: 0,
            flip: None,
        }
    }
}

pub(in crate::backend::kms) struct CursorPlane {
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
pub(in crate::backend::kms) fn plane(plan: &Plan) -> Result<Option<CursorPlane>> {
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
pub(in crate::backend::kms) struct Target<'a> {
    pub pointer: Rect,
    pub crtc: u32,
    /// The frame draws the pointer itself; the plane detaches.
    pub software: bool,
    /// HDR output colour the sprite is pre-encoded for.
    pub color: Option<&'a OutputColor>,
}

impl<'a> Target<'a> {
    pub(in crate::backend::kms) fn of(
        pointer: Rect,
        crtc: u32,
        software: bool,
        state: &'a crate::state::State,
    ) -> Self {
        Self {
            pointer,
            crtc,
            software,
            color: state.render.output_color.as_deref(),
        }
    }
}

impl CursorPlane {
    /// Whether the plane can show the pointer's current image.
    pub(in crate::backend::kms) fn fits(&self, cursor: &Cursor) -> bool {
        self.images.fits(cursor.image())
    }

    /// Move the plane to the sprite for a pointer at `pointer`, switching to a
    /// new image first when the cursor changed. Software cursor composition
    /// detaches the plane until a frame can use it again.
    pub(in crate::backend::kms) fn place(
        &mut self,
        req: &mut drm::AtomicRequest,
        target: Target<'_>,
        cursor: &Cursor,
    ) -> Result<()> {
        let Target {
            pointer,
            crtc,
            software,
            color,
        } = target;

        if software {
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

    /// Finalizes staged cursor buffer and visibility state after an atomic commit.
    pub(in crate::backend::kms) fn committed(&mut self, ok: bool, bypassed_flip: bool) {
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
