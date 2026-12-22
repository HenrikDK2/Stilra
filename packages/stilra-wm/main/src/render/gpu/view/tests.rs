use crate::{state::State, testing::scene::Scene};
use stilra_sys::{event::Poll, eventfd::EventFd};
use wm_core::layout::Rect;

/// There is one command slot: a monitor whose turn comes while the frame of another one
/// still runs keeps its damage, and the loop is woken when the slot is free.
#[stilra_unit::test]
fn a_monitor_waits_for_the_running_frame_of_another() {
    let mut scene = Scene::new(0);
    let state = &mut scene.state;
    state.add_outputs(1);
    state.display_replaced(1, (64, 48), 60_000);
    let Ok(renderer) = crate::gpu::Selection::Vulkan.open("headless", (64, 48)) else {
        return eprintln!("skipped: no Vulkan device");
    };
    state.render.gpu = Some(crate::gpu::Renderer::new(renderer));
    state.split_views(&[1, 2]);
    let poll = Poll::new().unwrap();
    let taken = |state: &mut State, output| {
        let taken = state.in_view(output, |state| state.gpu_taken(&poll));
        assert!(
            !state.in_view(output, |state| state.dirty.is_empty()),
            "damage waits too"
        );
        taken
    };

    for (busy, waiting) in [(1, 2), (2, 1), (1, 2)] {
        assert!(!taken(state, waiting));

        // The software renderer is done before it returns; an event stands in for a GPU.
        let done = EventFd::new(0, false).unwrap();
        state
            .draw_view(busy, |state| {
                state.gpu_compose_dumb(false).unwrap();
                let fence = done.try_clone().unwrap().into_fd();
                state.render.gpu.as_mut().unwrap().core.hold(fence, &poll)
            })
            .unwrap()
            .unwrap();
        state.in_view(busy, |state| state.dirty.add(Rect::new(0, 0, 200, 48)));
        assert!(taken(state, waiting));
        assert!(taken(state, waiting), "asking again changes nothing");

        done.signal(1).unwrap();
        assert_eq!(poll.wait().unwrap(), crate::gpu::CAPTURE);
        state.gpu_capture_wake(&poll);
        assert!(!taken(state, waiting));
        assert!(state.render.gpu.is_some(), "waiting is no lost device");
    }
}
