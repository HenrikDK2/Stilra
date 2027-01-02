//! Isolated process proving the damage a client reports on a held capture frame costs no
//! allocation beyond the dispatch itself: `wayland-backend` allocates its poll event
//! buffer on every dispatch, requests or not.

use std::io::Write;
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1;
use wayland_server::Resource;
use wm_capture::{content::Content, frame::Frame, frame::FrameData, frame::FrameObject};
use wm_capture_model::session::Session;
use wm_capture_proto::Data;
use wm_core_api::layout::Rect;
use wm_state::State;
use wm_testbed::Scene;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// `ext_image_copy_capture_frame_v1.damage_buffer`.
const DAMAGE_BUFFER: u32 = 2;

#[test]
fn warm_damage_requests_add_no_allocation() {
    let mut scene = Scene::new(1);
    let data = FrameData::new(1);
    let object = scene.clients[0]
        .0
        .create_resource::<ExtImageCopyCaptureFrameV1, Data<FrameData>, State>(
            &scene.display.handle(),
            1,
            Data(data.clone()),
        )
        .expect("frame");
    let crop = Rect::new(0, 0, 1920, 1080);
    let mut session = Session::new(1, None, Content::Output { cursor: false });
    session.frame = Some(Frame::new(FrameObject::Ext(object.clone(), data), crop));
    scene.state.capture.sessions.push(session);

    let id = object.id().protocol_id();
    let words: [u32; 6] = [id, (24 << 16) | DAMAGE_BUFFER, 10, 20, 300, 200];
    let message: [u8; 24] = std::array::from_fn(|i| words[i / 4].to_ne_bytes()[i % 4]);

    let mut dispatch = |requests: usize| {
        if requests > 0 {
            scene.clients[0].1.write_all(&message).expect("request");
        }

        let sent = scene.display.dispatch_clients(&mut scene.state);
        assert_eq!(sent.expect("dispatch"), requests);
    };

    let mut counted = |requests: usize| {
        let before = allocation_totals();
        count_thread_allocations(true);
        (0..100).for_each(|_| dispatch(requests));
        count_thread_allocations(false);
        let after = allocation_totals();

        (after.0 - before.0, after.1 - before.1)
    };

    counted(1);
    let idle = counted(0);
    assert_eq!(counted(1), idle, "allocations and bytes of 100 dispatches");

    let frame = scene.state.capture.sessions[0]
        .frame
        .as_ref()
        .expect("held");
    assert_eq!(frame.damage.rects(), [Rect::new(10, 20, 300, 200)]);
}
