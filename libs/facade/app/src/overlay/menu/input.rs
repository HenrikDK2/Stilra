use stilra_ui::{
    Text, TextStorage,
    interact::{PointerFeedback, PointerHit},
};

use stilra_wlclient::{PointerEvent, wayland_client::QueueHandle};

use super::{ActiveField, Input, Overlay, pointer};
use crate::text_field::{self, Clipboard};

pub(super) fn dispatch<M, L, B: TextStorage>(
    window: &mut Overlay,
    model: &mut M,
    layout: &L,
    feedback: &mut PointerFeedback<usize>,
    text: &mut Text,
    (input, hit, field): (
        &mut impl FnMut(&mut M, Input, &L),
        &impl Fn(&M, &L, f64, f64) -> PointerHit<usize>,
        &mut Option<impl FnMut(&mut M, Option<Input>) -> Option<ActiveField<'_, B>>>,
    ),
) -> bool {
    let mut field_changed = false;

    for slot in &mut window.input {
        let mut event = stilra_sys::secret::take_input(slot, Input::Pointer(PointerEvent::Leave));

        if let Input::Pointer(event) = &mut event
            && pointer::route(event, feedback, &mut field_changed, |x, y| {
                let active_field = field.as_mut().and_then(|field| field(model, None));
                let dragging = pointer::dragging(active_field);
                pointer::hit(dragging, || hit(model, layout, x, y))
            })
        {
            continue;
        }

        if let Some(field) = field.as_mut().and_then(|field| field(model, Some(event))) {
            let (handled, editing) = edit_event(
                field,
                &mut window.clipboard,
                &window.queue,
                window.seat.serial(),
                text,
                event,
            );
            field_changed |= handled;

            if handled && editing {
                continue;
            }
        }

        input(model, event, layout);
    }

    window.input.clear();
    field_changed
}

fn edit_event<B: TextStorage>(
    ActiveField {
        edit,
        editing,
        export,
    }: ActiveField<'_, B>,
    clipboard: &mut Option<Clipboard>,
    queue: &QueueHandle<Overlay>,
    serial: u32,
    text: &mut Text,
    event: Input,
) -> (bool, bool) {
    let handled = match event {
        Input::Key(key) if editing => clipboard
            .as_mut()
            .is_some_and(|clipboard| clipboard.key(queue, serial, edit, key, export)),
        Input::Key(_) => false,
        Input::Pointer(event) => text_field::pointer(edit, text, event),
    };

    (handled, editing)
}
