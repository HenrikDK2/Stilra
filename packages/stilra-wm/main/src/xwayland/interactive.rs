use crate::state::State;

#[derive(Clone, Copy, Default)]
pub enum FixedAxis {
    #[default]
    None,
    X(i32),
    Y(i32),
}

impl FixedAxis {
    pub fn point(self, x: i32, y: i32) -> (i32, i32) {
        match self {
            Self::None => (x, y),
            Self::X(fixed) => (fixed, y),
            Self::Y(fixed) => (x, fixed),
        }
    }
}

pub(super) fn request(s: &mut State, id: u32, direction: u32, button: u32) {
    if s.session.lock.locked() {
        return;
    }

    if direction == 11 {
        s.cancel_window_drag(id);
        return;
    }

    let keyboard = matches!(direction, 9 | 10);

    if direction > 10 || s.drag.is_some() {
        return;
    }

    let pressed = s.seat.pressed_button.filter(|&(owner, _, _)| owner == id);

    let button = match (button, pressed) {
        (_, None) if keyboard => 272,
        (0, Some((_, code, _))) => code,
        (1, Some((_, 272, _))) => 272,
        (2, Some((_, 274, _))) => 274,
        (3, Some((_, 273, _))) => 273,
        _ => return,
    };

    // The existing tile already excludes X frame extents. Keep it as the
    // resize baseline when converting a tiled window to floating.
    let initial = s.model.rect(id).filter(|_| !s.model.fullscreen(id));
    s.start_interactive(id, button, direction <= 7 || direction == 9, false);

    if direction <= 7
        && s.drag.is_some()
        && let Some(rect) = initial
        && s.model.rect(id) != initial
    {
        s.model.place(id, rect);
        s.arrange();
    }

    if direction <= 7
        && let Some(drag) = &mut s.drag
    {
        if let Some(rect) = s.model.rect(id) {
            drag.geometry.rebase(
                (
                    s.pointer.hover.position.0 as i32,
                    s.pointer.hover.position.1 as i32,
                ),
                rect,
            );
        }

        drag.geometry.left = matches!(direction, 0 | 6 | 7);
        drag.geometry.top = direction <= 2;
        drag.edge = match direction {
            1 | 5 => FixedAxis::X(s.pointer.hover.position.0 as i32),
            3 | 7 => FixedAxis::Y(s.pointer.hover.position.1 as i32),
            _ => FixedAxis::None,
        };
    }
}
