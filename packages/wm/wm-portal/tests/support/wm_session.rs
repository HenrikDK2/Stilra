//! Session and pool requests: records them, allocates memfd slots and keeps
//! the armed queue of the current pool.
use super::{
    wm::{
        WmState,
        protocol::{
            wm_share_pool_v1::{self, WmSharePoolV1},
            wm_share_session_v1::{self, WmShareSessionV1},
        },
    },
    wm_capture::{FORMAT_XRGB8888, LivePool, PoolRecord, SessionLink, SessionRecord},
    wm_requests::source_spec,
};

use std::{fs::File, os::fd::AsFd};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource};
use wm_portal::capture::memory;

/// Bytes per XR24 pixel.
pub(super) const BYTES_PER_PIXEL: u32 = 4;

const PAGE_SIZE: u32 = 4096;

/// Which session and pool generation a `wm_share_pool_v1` belongs to.
pub(super) struct PoolTag {
    session: usize,
    generation: u32,
}

/// Sends `capture_failed(stale)` for every armed slot of the current pool
/// and empties the armed queue.
pub(super) fn fail_armed(record: &mut SessionRecord, link: &SessionLink) {
    let Some(pool) = &link.pool else {
        record.armed.clear();
        return;
    };

    for slot in record.armed.drain(..) {
        pool.resource
            .capture_failed(slot, wm_share_pool_v1::CaptureError::Stale);
    }
}

fn buffer_pool(state: &mut WmState, index: usize, request: PoolRecord, pool: WmSharePoolV1) {
    let record = &mut state.capture.sessions[index];
    let link = &mut state.capture.links[index];
    let generation = pool.data::<PoolTag>().expect("pool tag").generation;
    let valid = !link.inert
        && request.serial == link.serial
        && request.slots > 0
        && request.fourcc == FORMAT_XRGB8888
        && request.memory & memory::MEMFD != 0;

    record.pools.push(PoolRecord {
        accepted: valid,
        ..request.clone()
    });

    if !valid {
        pool.alloc_failed();
        return;
    }

    // The old pool turns inert: its pending captures fail.
    fail_armed(record, link);

    let stride = request.max_width * BYTES_PER_PIXEL;
    let size = (stride * request.max_height).next_multiple_of(PAGE_SIZE);
    let files: Vec<File> = (0..request.slots).map(|_| slot_file(size)).collect();

    for (slot, file) in files.iter().enumerate() {
        pool.slot_memfd(slot as u32, file.as_fd(), 0, stride, size);
    }

    pool.done(request.fourcc, 0, 0, request.max_width, request.max_height);
    link.pool = Some(LivePool {
        resource: pool,
        generation,
        files,
        stride,
        width: request.max_width,
        height: request.max_height,
    });
}

/// Size-sealed memfd, zero filled.
fn slot_file(size: u32) -> File {
    let file = stilra_sys::memory::anonymous_file().unwrap();

    file.set_len(u64::from(size)).unwrap();
    stilra_sys::memory::seal_size(&file).unwrap();

    file
}

fn modifier_list(bytes: &[u8]) -> Vec<u64> {
    let (modifiers, _) = bytes.as_chunks::<{ size_of::<u64>() }>();

    modifiers.iter().copied().map(u64::from_ne_bytes).collect()
}

impl Dispatch<WmShareSessionV1, usize> for WmState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &WmShareSessionV1,
        request: wm_share_session_v1::Request,
        index: &usize,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let index = *index;
        let record = &mut state.capture.sessions[index];

        match request {
            wm_share_session_v1::Request::Stop { reason } => {
                record.stopped = Some(u32::from(reason));
                state.capture.links[index].inert = true;
            }
            wm_share_session_v1::Request::BufferPool {
                id,
                serial,
                slots,
                fourcc,
                modifiers,
                memory,
                max_width,
                max_height,
            } => {
                let link = &mut state.capture.links[index];
                let generation = link.next_pool;

                link.next_pool += 1;

                let tag = PoolTag {
                    session: index,
                    generation,
                };

                let pool = data_init.init(id, tag);
                let request = PoolRecord {
                    serial,
                    slots,
                    fourcc,
                    modifiers: modifier_list(&modifiers),
                    memory,
                    max_width,
                    max_height,
                    accepted: false,
                };

                buffer_pool(state, index, request, pool);
            }
            wm_share_session_v1::Request::Refresh => record.refreshes += 1,
            wm_share_session_v1::Request::Retarget { source } => {
                record.retargets.push(source_spec(&source));
            }
            wm_share_session_v1::Request::Pause { on } => record.pauses.push(on != 0),
            wm_share_session_v1::Request::ViewerAdded { viewer_id, name } => {
                record.viewers_added.push((viewer_id, name));
            }
            wm_share_session_v1::Request::ViewerRemoved { viewer_id } => {
                record.viewers_removed.push(viewer_id);
            }
            wm_share_session_v1::Request::Transport { memory } => record.transports.push(memory),
            other => panic!("unexpected wm_share_session_v1 request {other:?}"),
        }
    }
}

impl Dispatch<WmSharePoolV1, PoolTag> for WmState {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &WmSharePoolV1,
        request: wm_share_pool_v1::Request,
        tag: &PoolTag,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let record = &mut state.capture.sessions[tag.session];
        let link = &mut state.capture.links[tag.session];
        let current = link
            .pool
            .as_ref()
            .is_some_and(|pool| pool.generation == tag.generation);

        // Real wm posts the already_armed protocol error, which ends the
        // portal's connection; fail the flow right here instead.
        if let wm_share_pool_v1::Request::Capture { slot } = &request
            && current
            && record.armed.contains(slot)
        {
            panic!("capture on slot {slot}, already armed (wm: already_armed protocol error)");
        }

        match request {
            wm_share_pool_v1::Request::Capture { slot } if current && !link.inert => {
                record.armed.push(slot);
            }
            wm_share_pool_v1::Request::Capture { slot } => {
                record.stale_captures += 1;
                resource.capture_failed(slot, wm_share_pool_v1::CaptureError::Stale);
            }
            wm_share_pool_v1::Request::Destroy if current => {
                record.armed.clear();
                link.pool = None;
            }
            wm_share_pool_v1::Request::Destroy => {}
            other => panic!("unexpected wm_share_pool_v1 request {other:?}"),
        }
    }
}
