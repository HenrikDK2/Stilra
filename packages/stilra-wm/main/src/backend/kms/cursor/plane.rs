//! The pointer as one display shows it.
use crate::backend::kms::cursor::cursor_motion_needs_frame;
use crate::render::views::frame::ViewsFrameState as _;
use wm_core::layout::Rect;
use wm_core::sprite::sprite_rect;
use wm_scanout_model::cursor::CursorPlane;
use wm_scanout_model::cursor::Target;

#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::FlipState;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::PROBES;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::cursor_only_frame;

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
            self.moved |= cursor_motion_needs_frame(state) && !(away && self.away);
        }

        self.moved |= away != self.away;
        self.away = away;
    }
}

/// The plane target of `pointer` on the display at hand.
pub(in crate::backend::kms) fn target_of<'a>(
    pointer: &Pointer,
    crtc: u32,
    software: bool,
    state: &'a crate::state::State,
) -> Target<'a> {
    Target {
        pointer: state.on_monitor(pointer.rect),
        crtc,
        hidden: software || pointer.away,
        color: state.render.output_color.as_deref(),
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn cursor_only_request_uses_the_staged_image_until_commit_confirms_it() {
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
