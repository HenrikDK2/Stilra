//! Allocation counts of the per-frame callback and presentation feedback path.

use std::io::Read;
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::{
    self, WpPresentationFeedback,
};
use wayland_server::protocol::wl_callback::WlCallback;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource};
use wm_core_api::layout::Rect;
use wm_render::frame_callbacks::FrameCallbacksState as _;
use wm_render::presentation::PresentationSurface as _;
use wm_state::State;
use wm_testbed::{Scene, SurfaceData};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const SURFACES: usize = 8;
const FRAMES: usize = 100;

struct FeedbackData;

impl Dispatch<WpPresentationFeedback, FeedbackData> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpPresentationFeedback,
        _: wp_presentation_feedback::Request,
        _: &FeedbackData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

fn count_allocs(mut work: impl FnMut()) -> u64 {
    let (before, _) = allocation_totals();
    count_thread_allocations(true);
    work();
    count_thread_allocations(false);
    let (after, _) = allocation_totals();

    after - before
}

/// A client's requests for one frame: a callback and a feedback on every surface.
fn request_frame(scene: &mut Scene, feedback: bool) {
    let handle = scene.display.handle();
    let client = scene.clients[0].0.clone();

    for surface in &mut scene.state.surfaces {
        let callback = client
            .create_resource::<WlCallback, SurfaceData, State>(&handle, 1, SurfaceData)
            .expect("callback");
        surface.frames.callbacks.push(callback);
        surface.frames.committed = surface.frames.callbacks.len();

        if feedback {
            let object = client
                .create_resource::<WpPresentationFeedback, FeedbackData, State>(
                    &handle,
                    1,
                    FeedbackData,
                )
                .expect("feedback");
            assert!(object.is_alive());
            surface.frames.presentation.pending.push(object);
        }
    }
}

/// Sends the queued events and reads them, as a client that keeps up does.
fn drain(scene: &mut Scene) {
    scene.display.flush_clients().expect("flush");
    let mut bytes = [0; 4096];

    while matches!((&scene.clients[0].1).read(&mut bytes), Ok(read) if read > 0) {}
}

/// Returns the allocations of `FRAMES` compositor frames, without the client's requests.
fn frames(scene: &mut Scene, feedback: bool) -> u64 {
    let mut total = 0;

    for _ in 0..FRAMES {
        request_frame(scene, feedback);
        total += count_allocs(|| {
            let state = &mut scene.state;

            for surface in &mut state.surfaces {
                surface.commit_feedback(&mut state.trace);
            }

            assert!(state.pending_callbacks());
            state.callbacks(Some(120), |_| 0);
        });
        assert!(
            scene
                .state
                .surfaces
                .iter()
                .all(|s| s.frames.callbacks.is_empty())
        );
        drain(scene);
    }

    total
}

/// One test: the counting thread is a process-wide choice, so parallel tests would take it
/// from each other.
#[test]
fn a_frame_of_callbacks_and_feedback_reports_its_allocations() {
    let mut scene = Scene::new(1);

    for id in 0..SURFACES {
        let index = scene.surface(0, id as u32 + 2);
        let surface = &mut scene.state.surfaces[index];
        surface.mapped = true;
        surface.rect = Some(Rect::new(id as i32 * 200, 0, 200, 200));
    }

    warm_callback_checks_do_not_allocate();

    // Warm the reused vectors and the client's object map.
    frames(&mut scene, true);
    let callbacks = frames(&mut scene, false);
    let settled = frames(&mut scene, false);
    // The first run after a change of shape may still grow a vector once.
    frames(&mut scene, true);
    let feedback = frames(&mut scene, true);

    // The protocol library's own share: one `presented` event, nothing of ours around it.
    let lone = scene.clients[0]
        .0
        .create_resource::<WpPresentationFeedback, FeedbackData, State>(
            &scene.display.handle(),
            1,
            FeedbackData,
        )
        .expect("feedback");
    let presented = count_allocs(|| {
        lone.presented(0, 1, 2, 3, 0, 4, wp_presentation_feedback::Kind::Vsync);
    });
    let idle = count_allocs(|| {
        for _ in 0..FRAMES {
            assert!(!scene.state.pending_callbacks());
        }
    });
    println!(
        "frames: idle={idle} callbacks={callbacks} settled={settled} feedback={feedback} presented={presented}"
    );
    assert_eq!(idle, 0, "idle check");
    assert_eq!(settled, 0, "frame callbacks");
    // wayland-server marshals an event of that many arguments on the heap.
    assert_eq!(
        feedback,
        presented * (SURFACES * FRAMES) as u64,
        "feedback adds only the library's event allocations"
    );
}

/// The per-frame callback check over damaged and idle frames.
fn warm_callback_checks_do_not_allocate() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    state.pointer.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(index as i32 * 32, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }

    let mut frame = || {
        // A damaged frame, then the callback-only check of an idle one.
        state.dirty.add(Rect::new(0, 0, 8, 8));
        state.dirty.clear();
        let check = state.pending_callback_check().expect("waiting callbacks");
        assert!(check.callbacks_only);
        check.recycle(&state);
        state.callbacks.occlusion.recycle(state.occluded_ids());
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_thread_allocations(true);
    (0..100).for_each(|_| frame());
    count_thread_allocations(false);
    assert_eq!(allocation_totals(), before);
}
