//! Pool allocation capture-epoch invalidation tests.
use super::super::{
    protocol::{wm_share_pool_v1::WmSharePoolV1, wm_share_session_v1::WmShareSessionV1},
    session::{PoolData, SessionData},
};
use crate::{
    capture::{
        ShareStreams as _, Stream, hdr_stream::XR30, ring::Ring, source::ShareSource,
        stream::XRGB8888,
    },
    state::{State, access::AccessState as _},
};
use wayland_server::{Client, DisplayHandle, Resource};

fn allocate_pool(state: &mut State, display: &DisplayHandle, client: &Client, fourcc: u32) {
    let pool = client
        .create_resource::<WmSharePoolV1, PoolData, State>(display, 1, PoolData(1))
        .unwrap();
    let pool_id = pool.id().protocol_id();
    state.capture.stream_mut(1).unwrap().allocating = Some(pool);
    let ring = Ring::allocate(1, 64, 32, false, fourcc).unwrap();
    state.pool_allocated(1, pool_id, Some(ring));
}

#[stilra_unit::test]
fn pq_pool_switch_invalidates_capture_epoch() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let handle = display.handle();
    let client = state.surfaces[1].obj.client().unwrap();
    let area = state.bounds();
    let size = (area.w, area.h);
    let session = client
        .create_resource::<WmShareSessionV1, SessionData, State>(&handle, 2, SessionData(1))
        .unwrap();
    let mut stream = Stream::new(
        1,
        session,
        client.id(),
        ShareSource::Output {
            output: "WM-1".into(),
        },
        area,
        false,
        size,
        size,
    );
    stream.pq_offered = true;
    state.capture.streams.push(stream);

    let mut expected = state.capture.epoch;

    // Initial SDR pool allocation leaves PQ state unchanged (false -> false).
    allocate_pool(&mut state, &handle, &client, XRGB8888);
    assert_eq!(state.capture.epoch, expected);

    // Reallocating with the same SDR format keeps the epoch unchanged.
    allocate_pool(&mut state, &handle, &client, XRGB8888);
    assert_eq!(state.capture.epoch, expected);

    // Switching from SDR (XRGB8888) to PQ (XR30) invalidates the capture epoch.
    state.dirty.clear();
    allocate_pool(&mut state, &handle, &client, XR30);
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);
    assert!(!state.dirty.is_empty());

    // Reallocating while staying in PQ (XR30) keeps the epoch unchanged.
    allocate_pool(&mut state, &handle, &client, XR30);
    assert_eq!(state.capture.epoch, expected);

    // Switching back from PQ (XR30) to SDR (XRGB8888) invalidates the capture epoch.
    state.dirty.clear();
    allocate_pool(&mut state, &handle, &client, XRGB8888);
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);
    assert!(!state.dirty.is_empty());
}
