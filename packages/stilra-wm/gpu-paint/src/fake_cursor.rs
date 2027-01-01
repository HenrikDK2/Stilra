use wm_core_api::layout::Rect;
use wm_kms_scanout::planes::Slot;
use wm_kms_scanout::scanout::request::{self, CursorImage};
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;
use wm_trace_model::Event;

/// The cursor sprite of fake-device frames.
pub fn fake_cursor(state: &State) -> CursorImage {
    // The plane buffer has the device's cursor size, whatever the image size.
    let side = state
        .direct
        .planes
        .as_ref()
        .and_then(|planner| planner.cursor_buffer_size())
        .unwrap_or((64, 64));

    CursorImage {
        fb: 1000,
        rect: kms_cursor_rect(state, side),
    }
}

pub fn kms_cursor_rect(state: &State, size: (i32, i32)) -> Rect {
    let hotspot = state.pointer.cursor.image().hotspot;
    state.on_monitor(Rect::new(
        state.pointer.hover.position.0 as i32 - hotspot.0 as i32,
        state.pointer.hover.position.1 as i32 - hotspot.1 as i32,
        size.0,
        size.1,
    ))
}

pub fn fake_cursor_attached(state: &State) -> bool {
    let Some(scanout) = state.direct.scanout.as_ref() else {
        return false;
    };

    let Some(plane) = scanout.plane(Slot::Cursor) else {
        return false;
    };

    scanout.request.iter().any(|entry| {
        entry.plane == plane.id && entry.prop == request::Prop::FbId && entry.value != 0
    })
}

/// Moves an attached fake cursor plane without rebuilding other planes.
pub fn move_fake_cursor_plane(state: &mut State, rect: Rect) -> bool {
    let Some(scanout) = state.direct.scanout.as_mut().filter(|s| s.fake.is_some()) else {
        return false;
    };

    let Some(plane) = scanout.plane(Slot::Cursor) else {
        return false;
    };

    let mut attached = false;

    for assignment in scanout.request.iter_mut().filter(|a| a.plane == plane.id) {
        match assignment.prop {
            request::Prop::CrtcX => {
                assignment.value = rect.x as i64 as u64;
                attached = true;
            }
            request::Prop::CrtcY => assignment.value = rect.y as i64 as u64,
            _ => {}
        }
    }

    if attached {
        state
            .trace
            .push(Event::Number("kms-cursor-x", rect.x as i64 as u64));
    }

    attached
}
