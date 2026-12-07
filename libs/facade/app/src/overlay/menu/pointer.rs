use stilra_ui::interact::{PointerFeedback, PointerHit};
use stilra_wlclient::{BUTTON_LEFT, PointerEvent, monotonic_ns};

use super::super::Overlay;

pub(super) fn dragging<B: stilra_ui::TextStorage>(
    field: Option<super::ActiveField<'_, B>>,
) -> bool {
    field.is_some_and(|(edit, editing, _)| editing && edit.pointer_dragging())
}

pub(super) fn hit(
    text_dragging: bool,
    action: impl FnOnce() -> PointerHit<usize>,
) -> PointerHit<usize> {
    if text_dragging {
        PointerHit::Text
    } else {
        action()
    }
}

pub(super) fn route(
    event: &mut PointerEvent,
    feedback: &mut PointerFeedback<usize>,
    dirty: &mut bool,
    hit: impl FnOnce(f64, f64) -> PointerHit<usize>,
) -> bool {
    let now = monotonic_ns();
    let Some((x, y)) = event.position() else {
        if *event == PointerEvent::Leave {
            *dirty |= feedback.track(None, now);
        }

        return false;
    };

    let target = hit(x, y);

    if let PointerEvent::Button {
        button: BUTTON_LEFT,
        pressed,
        ..
    } = event
    {
        let (changed, activated) = feedback.button(target, *pressed, now);
        *dirty |= changed;

        if activated.is_some() {
            *pressed = true;
            return false;
        }

        return *pressed && target.action().is_some();
    }

    *dirty |= feedback.track(target.action(), now);
    false
}

pub(super) fn refresh(
    window: &mut Overlay,
    feedback: &mut PointerFeedback<usize>,
    now: u64,
    text_dragging: bool,
    hit: impl FnOnce(f64, f64) -> PointerHit<usize>,
) -> (bool, u64) {
    let action = point(window, text_dragging, hit);
    let changed = feedback.track(action, now);

    window
        .pointer_motion
        .as_ref()
        .map_or((changed, now), |motion| {
            (changed || motion.frame_due(), motion.sample(now))
        })
}

fn point(
    window: &mut Overlay,
    text_dragging: bool,
    hit: impl FnOnce(f64, f64) -> PointerHit<usize>,
) -> Option<usize> {
    window.seat.pointer_focus()?;

    let (x, y) = window.seat.position();

    let target = if text_dragging {
        PointerHit::Text
    } else if window
        .dialog
        .is_some_and(|dialog| dialog.drag.contains(x as i32, y as i32))
    {
        PointerHit::Drag
    } else {
        hit(x, y)
    };

    window.seat.set_pointer_cursor(
        window.cursor_shapes.as_ref(),
        &window.queue,
        crate::pointer::shape(target),
    );

    target.action()
}
