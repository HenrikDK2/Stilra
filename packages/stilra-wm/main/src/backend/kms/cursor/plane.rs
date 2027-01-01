//! The cursor plane: its properties, what it shows and where a frame places it.
use super::{CursorImages, flip::commit_plane_visibility, sanitize_cursor_size};
use crate::{
    backend::kms::{Plan, plan::Result},
    cursor_theme::Image,
    prelude::*,
    render::output_color::OutputColor,
};
use stilra_sys_display::drm;
use wm_core::{layout::Rect, sprite::sprite_rect};
use wm_input::cursor::Cursor;

/// The pointer as this display shows it.
pub(in crate::backend::kms) struct Pointer {
    pub rect: Rect,
    pub plane: Option<CursorPlane>,
    pub moved: bool,
    /// The pointer is on another monitor; the plane is off here.
    pub away: bool,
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
            away: false,
            generation: 0,
            flip: None,
        }
    }

    /// Notes where the pointer is now. A new place needs a frame when it shows here.
    pub(in crate::backend::kms) fn follow(&mut self, state: &crate::state::State) {
        // The seat also moves on pointer warps and survives a VT switch.
        let (x, y) = state.pointer.hover.position;
        let position = (x as i32, y as i32);
        let away = state.views.several() && {
            let at = Rect::new(position.0, position.1, 1, 1);
            let sprite = sprite_rect(at, state.pointer.cursor.image());
            sprite.clip(state.drawn_area()).is_empty()
        };

        if (self.rect.x, self.rect.y) != position {
            (self.rect.x, self.rect.y) = position;
            self.moved |= state.cursor_motion_needs_frame() && !(away && self.away);
        }

        self.moved |= away != self.away;
        self.away = away;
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
    /// In pixels of this display.
    pub pointer: Rect,
    pub crtc: u32,
    /// The frame draws the pointer itself or has none; the plane detaches.
    pub hidden: bool,
    /// HDR output colour the sprite is pre-encoded for.
    pub color: Option<&'a OutputColor>,
}

impl<'a> Target<'a> {
    pub(in crate::backend::kms) fn of(
        pointer: &Pointer,
        crtc: u32,
        software: bool,
        state: &'a crate::state::State,
    ) -> Self {
        Self {
            pointer: state.on_monitor(pointer.rect),
            crtc,
            hidden: software || pointer.away,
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
    pub(in crate::backend::kms) fn stage_alone(
        &mut self,
        target: &Target<'_>,
        cursor: &Cursor,
    ) -> Result<()> {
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

fn cursor_only_frame(
    target: &Target<'_>,
    image: &Image,
    stage: impl FnOnce() -> Result<u32>,
) -> Result<Option<wm_kms::scanout::request::CursorImage>> {
    if target.hidden {
        return Ok(None);
    }

    Ok(Some(wm_kms::scanout::request::CursorImage {
        fb: stage()?,
        rect: sprite_rect(target.pointer, image),
    }))
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn cursor_only_request_uses_the_staged_image_until_commit_confirms_it() {
    use super::{color::PROBES, flip::FlipState};

    let (_display, state, _client) = crate::backend::kms::cursor_state();
    let image = state.pointer.cursor.image();
    let mut flips = FlipState::default();
    let mut target = Target {
        pointer: Rect::new(120, 64, 0, 0),
        crtc: 7,
        hidden: false,
        color: None,
    };
    let submit = |flips: &mut FlipState, generation, key| {
        cursor_only_frame(&target, image, || {
            let slot = flips.stage(generation, key).unwrap_or(flips.shown);
            Ok([20, 77][slot])
        })
        .unwrap()
        .unwrap()
        .fb
    };
    assert_eq!(submit(&mut flips, 1, None), 77);

    flips.committed(false);
    assert_eq!(flips.shown, 0);
    assert_eq!(submit(&mut flips, 1, None), 77);
    flips.committed(true);
    assert_eq!(submit(&mut flips, 1, Some([17; PROBES.len()])), 20);
    flips.committed(true);
    assert_eq!(flips.shown, 0);

    target.hidden = true;
    assert!(
        cursor_only_frame(&target, image, || panic!("staged a hidden sprite"))
            .unwrap()
            .is_none()
    );
}
